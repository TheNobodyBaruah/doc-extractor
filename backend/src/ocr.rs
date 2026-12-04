use anyhow::{anyhow, Context, Result};
use std::path::Path;
use std::process::Command;
use tempfile::TempDir;

use crate::config::OcrMode;

#[derive(Debug, Clone)]
pub struct ParsedDocument {
    pub text: String,
    pub engine: String,
}

const MIN_NATIVE_TEXT_CHARS: usize = 40;

pub async fn parse_pdf_with_ocr(
    pdf_path: &Path,
    mode: OcrMode,
    tesseract_lang: &str,
) -> Result<ParsedDocument> {
    let path = pdf_path.to_path_buf();
    let lang = tesseract_lang.to_string();

    tokio::task::spawn_blocking(move || extract_blocking(&path, mode, &lang))
        .await
        .context("PDF/OCR blocking task panicked")?
}

fn extract_blocking(pdf_path: &Path, mode: OcrMode, lang: &str) -> Result<ParsedDocument> {
    if mode != OcrMode::Always {
        if let Ok(raw_native) = pdf_extract::extract_text(pdf_path) {
            let cleaned = normalize_line_endings(&raw_native);
            if cleaned.trim().len() >= MIN_NATIVE_TEXT_CHARS || mode == OcrMode::Off {
                return Ok(ParsedDocument {
                    text: cleaned,
                    engine: "pdf_extract".to_string(),
                });
            }
            tracing::info!(
                "Native PDF text too sparse ({} chars) for {:?}; engaging Tesseract OCR",
                cleaned.trim().len(),
                pdf_path
            );
        } else if mode == OcrMode::Off {
            return Err(anyhow!(
                "Native PDF text extraction failed and OCR_MODE=off"
            ));
        }
    }

    match run_tesseract_ocr(pdf_path, lang) {
        Ok(ocr_text) if !ocr_text.trim().is_empty() => Ok(ParsedDocument {
            text: normalize_line_endings(&ocr_text),
            engine: format!("tesseract_ocr({})", lang),
        }),
        Ok(_) => Err(anyhow!("Tesseract OCR produced empty output")),
        Err(ocr_err) => {
            tracing::warn!(
                "Tesseract OCR unavailable or failed ({}); falling back to native pdf_extract",
                ocr_err
            );
            let native = pdf_extract::extract_text(pdf_path)
                .with_context(|| format!("Both OCR ({}) and pdf_extract failed", ocr_err))?;
            let cleaned = normalize_line_endings(&native);
            if cleaned.trim().is_empty() {
                return Err(anyhow!(
                    "Extracted document text is empty after both OCR and native extraction"
                ));
            }
            Ok(ParsedDocument {
                text: cleaned,
                engine: "pdf_extract_fallback".to_string(),
            })
        }
    }
}

fn run_tesseract_ocr(pdf_path: &Path, lang: &str) -> Result<String> {
    let tmp_dir = TempDir::new().context("Failed to create temp dir for OCR rasterization")?;
    let prefix = tmp_dir.path().join("page");

    // Step 1: Render PDF pages to high-DPI PNG images using poppler's pdftoppm
    let render_output = Command::new("pdftoppm")
        .arg("-png")
        .arg("-r")
        .arg("300")
        .arg(pdf_path)
        .arg(&prefix)
        .output()
        .context("Failed to invoke `pdftoppm` (install poppler-utils)")?;

    if !render_output.status.success() {
        return Err(anyhow!(
            "pdftoppm failed: {}",
            String::from_utf8_lossy(&render_output.stderr)
        ));
    }

    // Collect rendered PNG pages in deterministic page order
    let mut page_images: Vec<_> = std::fs::read_dir(tmp_dir.path())?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("png"))
        .collect();
    page_images.sort();

    if page_images.is_empty() {
        return Err(anyhow!("pdftoppm produced zero page images"));
    }

    // Step 2: Run Tesseract LSTM OCR engine on each page image
    let mut full_text = String::new();
    for (idx, img_path) in page_images.iter().enumerate() {
        let ocr_out = Command::new("tesseract")
            .arg(img_path)
            .arg("stdout")
            .arg("-l")
            .arg(lang)
            .arg("--oem")
            .arg("1") // Neural net LSTM engine only
            .arg("--psm")
            .arg("6") // Uniform block of text
            .output()
            .context("Failed to invoke `tesseract` (install tesseract-ocr)")?;

        if !ocr_out.status.success() {
            return Err(anyhow!(
                "tesseract failed on page {}: {}",
                idx + 1,
                String::from_utf8_lossy(&ocr_out.stderr)
            ));
        }

        if idx > 0 {
            full_text.push_str("\n\n");
        }
        full_text.push_str(&String::from_utf8_lossy(&ocr_out.stdout));
    }

    Ok(full_text)
}

fn normalize_line_endings(input: &str) -> String {
    input.replace("\r\n", "\n").replace('\r', "\n")
}
