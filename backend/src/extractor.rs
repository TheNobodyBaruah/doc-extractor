use anyhow::{anyhow, Result};
use sqlx::PgPool;
use std::collections::HashMap;
use std::path::Path;
use uuid::Uuid;

use crate::config::Config;
use crate::llm::{GeminiClient, LlmFieldExtraction};
use crate::models::{DocumentVersionRow, ExtractedValueRow};
use crate::ocr::parse_pdf_with_ocr;

/// Collapse all whitespace sequences into a single ASCII space and trim.
/// Used for position-independent comparison across document revisions.
pub fn normalize_whitespace(input: &str) -> String {
    input.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Hallucination Defense:
/// Verifies that `quoted` appears verbatim inside `document_text`.
/// 1. First checks exact substring match.
/// 2. If PDF extraction inserted line breaks inside a passage (e.g. "Total Due:\n$5,230.29"),
///    performs a whitespace-normalized match and returns the exact verbatim slice from `document_text`.
/// 3. Returns `None` if the quote cannot be verified verbatim — forcing a Gap.
pub fn verify_verbatim_evidence(document_text: &str, quoted: &str) -> Option<String> {
    let trimmed = quoted.trim();
    if trimmed.is_empty() {
        return None;
    }

    // Fast path: exact verbatim substring
    if document_text.contains(trimmed) {
        return Some(trimmed.to_string());
    }

    // Whitespace-collapsed verbatim span matching (handles PDF line-wrap splits without allowing paraphrasing)
    let target_norm = normalize_whitespace(trimmed);
    if target_norm.is_empty() {
        return None;
    }

    let mut norm_doc = String::with_capacity(document_text.len());
    // Maps each byte index in `norm_doc` -> (start_byte, end_byte) in `document_text`
    let mut byte_map: Vec<(usize, usize)> = Vec::with_capacity(document_text.len());
    let mut in_ws = false;

    for (byte_idx, ch) in document_text.char_indices() {
        let ch_len = ch.len_utf8();
        if ch.is_whitespace() {
            if !norm_doc.is_empty() && !in_ws {
                norm_doc.push(' ');
                byte_map.push((byte_idx, byte_idx + ch_len));
                in_ws = true;
            }
        } else {
            in_ws = false;
            let mut buf = [0u8; 4];
            let encoded = ch.encode_utf8(&mut buf);
            norm_doc.push(ch);
            for _ in 0..encoded.len() {
                byte_map.push((byte_idx, byte_idx + ch_len));
            }
        }
    }

    if let Some(norm_start) = norm_doc.find(&target_norm) {
        let norm_end = norm_start + target_norm.len();
        if norm_start < byte_map.len() && norm_end <= byte_map.len() && norm_end > 0 {
            let orig_start = byte_map[norm_start].0;
            let orig_end = byte_map[norm_end - 1].1;
            return Some(document_text[orig_start..orig_end].to_string());
        }
    }

    None
}

pub async fn run_extraction_for_version(
    pool: &PgPool,
    config: &Config,
    gemini: &GeminiClient,
    version_row: &DocumentVersionRow,
) -> Result<()> {
    // Load parent document type
    let (doc_type,): (String,) = sqlx::query_as("SELECT doc_type FROM documents WHERE id = $1")
        .bind(&version_row.document_id)
        .fetch_one(pool)
        .await?;

    let expected_fields = config.expected_fields.get(&doc_type).ok_or_else(|| {
        anyhow!(
            "No expected fields configured for document type '{}'",
            doc_type
        )
    })?;

    // 1. Parse PDF (native + OCR fallback/engine)
    let parsed = parse_pdf_with_ocr(
        Path::new(&version_row.file_path),
        config.ocr_mode,
        &config.tesseract_lang,
    )
    .await?;

    // Persist parsed_text immediately so even if LLM fails, the text is inspectable
    sqlx::query(
        r#"
        UPDATE document_versions
        SET parsed_text = $2, ocr_engine = $3, updated_at = NOW()
        WHERE id = $1
        "#,
    )
    .bind(version_row.id)
    .bind(&parsed.text)
    .bind(&parsed.engine)
    .execute(pool)
    .await?;

    // 2. Call Gemini API with Structured Output
    let llm_result = gemini
        .extract_fields(&doc_type, expected_fields, &parsed.text)
        .await?;

    let llm_by_field: HashMap<String, LlmFieldExtraction> = llm_result
        .fields
        .into_iter()
        .map(|f| (f.field_name.clone(), f))
        .collect();

    // 3. Load latest prior extracted version (if any) for review carry-over
    let prior_values_map =
        load_prior_extracted_values(pool, &version_row.document_id, version_row.version).await?;

    // 4. Atomic transaction: upsert extracted values (idempotent!) + mark version extracted
    let mut tx = pool.begin().await?;

    // Guard against concurrent double-completion
    let current_status: (String,) =
        sqlx::query_as("SELECT status FROM document_versions WHERE id = $1 FOR UPDATE")
            .bind(version_row.id)
            .fetch_one(&mut *tx)
            .await?;

    if current_status.0 == "extracted" || current_status.0 == "superseded" {
        tx.rollback().await?;
        return Ok(());
    }

    for field_def in expected_fields {
        let llm_entry = llm_by_field.get(&field_def.field);

        let (extracted_value, evidence_quote, evidence_normalized, is_gap, gap_reason) =
            match llm_entry {
                None => (
                    None,
                    None,
                    None,
                    true,
                    Some("Field was omitted by LLM response".to_string()),
                ),
                Some(entry) => {
                    let raw_val = entry
                        .value
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty());

                    match raw_val {
                        None => (
                            None,
                            None,
                            None,
                            true,
                            Some(
                                entry
                                    .reason
                                    .clone()
                                    .filter(|r| !r.trim().is_empty())
                                    .unwrap_or_else(|| "Not found in document text".to_string()),
                            ),
                        ),
                        Some(val) => {
                            let raw_evidence = entry.evidence.as_deref().unwrap_or("");
                            match verify_verbatim_evidence(&parsed.text, raw_evidence) {
                                Some(verified_verbatim) => {
                                    let norm = normalize_whitespace(&verified_verbatim);
                                    (
                                        Some(val.to_string()),
                                        Some(verified_verbatim),
                                        Some(norm),
                                        false,
                                        None,
                                    )
                                }
                                None => {
                                    // HALLUCINATION DEFENSE: drop unverified value and store as Gap
                                    tracing::warn!(
                                        doc_id = %version_row.document_id,
                                        version = version_row.version,
                                        field = %field_def.field,
                                        "Hallucination defense rejected unverified evidence: {:?}",
                                        raw_evidence
                                    );
                                    (
                                        None,
                                        None,
                                        None,
                                        true,
                                        Some(format!(
                                            "Hallucination defense: quoted evidence {:?} did not appear verbatim in document text",
                                            raw_evidence
                                        )),
                                    )
                                }
                            }
                        }
                    }
                }
            };

        // Re-extraction Carry-Over Decision
        let mut review_status = "pending".to_string();
        let mut corrected_value: Option<String> = None;
        let mut review_note: Option<String> = None;
        let mut reviewed_at = None;
        let mut carried_over = false;
        let mut carried_from_value_id: Option<Uuid> = None;
        let mut previous_value_id: Option<Uuid> = None;

        if let Some(prev) = prior_values_map.get(&field_def.field) {
            let evidence_unchanged = match (&evidence_normalized, &prev.evidence_normalized) {
                (Some(new_ev), Some(old_ev)) => new_ev == old_ev,
                (None, None) => is_gap && prev.is_gap,
                _ => false,
            };

            if evidence_unchanged {
                // Only mark carried_over if the previous version actually had a review decision
                if prev.review_status != "pending" {
                    review_status = prev.review_status.clone();
                    corrected_value = prev.corrected_value.clone();
                    review_note = prev.review_note.clone();
                    reviewed_at = prev.reviewed_at;
                    carried_over = true;
                    carried_from_value_id = Some(prev.id);
                }
            } else {
                // Evidence changed: force back to pending and link previous value/review for diff UI
                previous_value_id = Some(prev.id);
            }
        }

        // Idempotent upsert on (document_version_id, field_name)
        sqlx::query(
            r#"
            INSERT INTO extracted_values (
                document_version_id,
                field_name,
                field_type,
                extracted_value,
                evidence_quote,
                evidence_normalized,
                is_gap,
                gap_reason,
                review_status,
                corrected_value,
                review_note,
                reviewed_at,
                carried_over,
                carried_from_value_id,
                previous_value_id
            )
            VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15)
            ON CONFLICT (document_version_id, field_name) DO UPDATE SET
                extracted_value = EXCLUDED.extracted_value,
                evidence_quote = EXCLUDED.evidence_quote,
                evidence_normalized = EXCLUDED.evidence_normalized,
                is_gap = EXCLUDED.is_gap,
                gap_reason = EXCLUDED.gap_reason,
                review_status = EXCLUDED.review_status,
                corrected_value = EXCLUDED.corrected_value,
                review_note = EXCLUDED.review_note,
                reviewed_at = EXCLUDED.reviewed_at,
                carried_over = EXCLUDED.carried_over,
                carried_from_value_id = EXCLUDED.carried_from_value_id,
                previous_value_id = EXCLUDED.previous_value_id,
                updated_at = NOW()
            "#,
        )
        .bind(version_row.id)
        .bind(&field_def.field)
        .bind(&field_def.field_type)
        .bind(&extracted_value)
        .bind(&evidence_quote)
        .bind(&evidence_normalized)
        .bind(is_gap)
        .bind(&gap_reason)
        .bind(&review_status)
        .bind(&corrected_value)
        .bind(&review_note)
        .bind(reviewed_at)
        .bind(carried_over)
        .bind(carried_from_value_id)
        .bind(previous_value_id)
        .execute(&mut *tx)
        .await?;
    }

    sqlx::query(
        r#"
        UPDATE document_versions
        SET status = 'extracted',
            llm_prompt = $2,
            llm_raw_response = $3,
            error_message = NULL,
            locked_until = NULL,
            updated_at = NOW()
        WHERE id = $1
        "#,
    )
    .bind(version_row.id)
    .bind(&llm_result.prompt)
    .bind(&llm_result.raw_response)
    .execute(&mut *tx)
    .await?;

    sqlx::query("UPDATE documents SET updated_at = NOW() WHERE id = $1")
        .bind(&version_row.document_id)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;
    Ok(())
}

async fn load_prior_extracted_values(
    pool: &PgPool,
    document_id: &str,
    current_version: i32,
) -> Result<HashMap<String, ExtractedValueRow>> {
    if current_version <= 1 {
        return Ok(HashMap::new());
    }

    let prior_version_id: Option<(Uuid,)> = sqlx::query_as(
        r#"
        SELECT id
        FROM document_versions
        WHERE document_id = $1
          AND version < $2
          AND status = 'extracted'
        ORDER BY version DESC
        LIMIT 1
        "#,
    )
    .bind(document_id)
    .bind(current_version)
    .fetch_optional(pool)
    .await?;

    let Some((prev_ver_id,)) = prior_version_id else {
        return Ok(HashMap::new());
    };

    let rows = sqlx::query_as::<_, ExtractedValueRow>(
        "SELECT * FROM extracted_values WHERE document_version_id = $1",
    )
    .bind(prev_ver_id)
    .fetch_all(pool)
    .await?;

    Ok(rows
        .into_iter()
        .map(|r| (r.field_name.clone(), r))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verbatim_verification_accepts_exact_and_linewrapped_quotes() {
        let doc = "Invoice Number: INV-2025-0847\nTotal Due:\n$5,230.29\n";
        assert_eq!(
            verify_verbatim_evidence(doc, "Invoice Number: INV-2025-0847"),
            Some("Invoice Number: INV-2025-0847".to_string())
        );
        assert_eq!(
            verify_verbatim_evidence(doc, "Total Due: $5,230.29"),
            Some("Total Due:\n$5,230.29".to_string())
        );
    }

    #[test]
    fn verbatim_verification_rejects_hallucinations() {
        let doc = "Average asking rent for a one-bedroom unit reached $1,985 per month.";
        assert_eq!(
            verify_verbatim_evidence(doc, "Median household income is $85,000"),
            None
        );
        assert_eq!(
            verify_verbatim_evidence(doc, "Average rent was $1,985/mo"),
            None
        );
    }
}
