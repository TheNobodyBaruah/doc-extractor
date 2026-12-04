use anyhow::{anyhow, Context, Result};
use reqwest::Client;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::config::ExpectedField;

#[derive(Debug, Clone, Deserialize)]
pub struct LlmFieldExtraction {
    pub field_name: String,
    pub value: Option<String>,
    pub evidence: Option<String>,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct LlmExtractionEnvelope {
    fields: Vec<LlmFieldExtraction>,
}

#[derive(Debug, Clone)]
pub struct LlmExtractionResult {
    pub prompt: String,
    pub raw_response: String,
    pub fields: Vec<LlmFieldExtraction>,
}

pub struct GeminiClient {
    http: Client,
    api_key: String,
    model: String,
}

impl GeminiClient {
    pub fn new(api_key: String, model: String) -> Self {
        let http = Client::builder()
            .timeout(std::time::Duration::from_secs(90))
            .build()
            .expect("Failed to construct HTTP client");
        Self {
            http,
            api_key,
            model,
        }
    }

    pub async fn extract_fields(
        &self,
        doc_type: &str,
        expected_fields: &[ExpectedField],
        document_text: &str,
    ) -> Result<LlmExtractionResult> {
        let fields_spec = expected_fields
            .iter()
            .map(|f| format!("- {} (type: {})", f.field, f.field_type))
            .collect::<Vec<_>>()
            .join("\n");

        let prompt = format!(
            r#"You are a precision document extraction engine.
Document type: "{doc_type}"

Extract ONLY the following fields from the document text below:
{fields_spec}

STRICT RULES:
1. For every requested field, return an entry in the "fields" array with the exact "field_name".
2. "evidence" MUST be a VERBATIM substring copied character-for-character from the document text that directly proves the extracted "value" (include the field label if nearby, e.g. "Due Date: 2025-10-14" or "monthly rent of $2,350.00"). Do NOT paraphrase, reformat, or alter any characters in "evidence".
3. If a field is NOT explicitly present in the document text, you MUST set "value" to null, "evidence" to null, and provide a clear "reason" explaining why it is missing. NEVER guess or infer missing fields.
4. For found fields, format "value" cleanly according to its type (e.g. "$5,230.29" for money, "2025-10-14" for ISO dates when present, "4.2%" for percent, "24" for number) and set "reason" to null.

--- BEGIN DOCUMENT TEXT ---
{document_text}
--- END DOCUMENT TEXT ---"#
        );

        let url = format!(
            "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent",
            self.model
        );

        let response_schema = json!({
            "type": "OBJECT",
            "properties": {
                "fields": {
                    "type": "ARRAY",
                    "items": {
                        "type": "OBJECT",
                        "properties": {
                            "field_name": { "type": "STRING" },
                            "value": { "type": "STRING", "nullable": true },
                            "evidence": { "type": "STRING", "nullable": true },
                            "reason": { "type": "STRING", "nullable": true }
                        },
                        "required": ["field_name", "value", "evidence", "reason"]
                    }
                }
            },
            "required": ["fields"]
        });

        let payload = json!({
            "contents": [
                {
                    "role": "user",
                    "parts": [{ "text": prompt }]
                }
            ],
            "generationConfig": {
                "temperature": 0.0,
                "responseMimeType": "application/json",
                "responseSchema": response_schema
            }
        });

        let resp = self
            .http
            .post(&url)
            .header("x-goog-api-key", &self.api_key)
            .json(&payload)
            .send()
            .await
            .context("Failed to send request to Gemini API")?;

        let status = resp.status();
        let raw_body = resp
            .text()
            .await
            .context("Failed to read Gemini response body")?;

        if !status.is_success() {
            return Err(anyhow!(
                "Gemini API returned HTTP {}: {}",
                status.as_u16(),
                raw_body
            ));
        }

        let body_json: Value =
            serde_json::from_str(&raw_body).context("Failed to parse Gemini HTTP response JSON")?;

        let candidate_text = body_json
            .pointer("/candidates/0/content/parts/0/text")
            .and_then(|v| v.as_str())
            .ok_or_else(|| {
                anyhow!(
                    "Gemini response did not contain candidates[0].content.parts[0].text: {}",
                    raw_body
                )
            })?;

        let parsed: LlmExtractionEnvelope =
            serde_json::from_str(candidate_text).with_context(|| {
                format!(
                    "Gemini structured output JSON failed deserialization: {}",
                    candidate_text
                )
            })?;

        Ok(LlmExtractionResult {
            prompt,
            raw_response: raw_body,
            fields: parsed.fields,
        })
    }
}
