use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::env;
use std::path::PathBuf;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ExpectedField {
    pub field: String,
    #[serde(rename = "type")]
    pub field_type: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OcrMode {
    Auto,
    Always,
    Off,
}

impl OcrMode {
    pub fn from_str(val: &str) -> Self {
        match val.to_lowercase().as_str() {
            "always" => Self::Always,
            "off" => Self::Off,
            _ => Self::Auto,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Config {
    pub host: String,
    pub port: u16,
    pub database_url: String,
    pub redis_url: String,
    pub gemini_api_key: String,
    pub gemini_model: String,
    pub ocr_mode: OcrMode,
    pub tesseract_lang: String,
    pub storage_dir: PathBuf,
    pub fixtures_dir: PathBuf,
    pub seed_on_startup: bool,
    pub worker_concurrency: usize,
    pub lease_ttl_secs: i64,
    pub reconcile_interval_secs: u64,
    pub expected_fields: HashMap<String, Vec<ExpectedField>>,
}

impl Config {
    pub fn from_env() -> Result<Self> {
        let _ = dotenvy::dotenv();

        let fixtures_dir =
            PathBuf::from(env::var("FIXTURES_DIR").unwrap_or_else(|_| "./fixtures".to_string()));

        let expected_fields_path = fixtures_dir.join("expected-fields.json");
        let expected_fields_raw = std::fs::read_to_string(&expected_fields_path)
            .with_context(|| format!("Failed to read {:?}", expected_fields_path))?;
        let expected_fields: HashMap<String, Vec<ExpectedField>> =
            serde_json::from_str(&expected_fields_raw)
                .context("Invalid expected-fields.json format")?;

        Ok(Self {
            host: env::var("HOST").unwrap_or_else(|_| "0.0.0.0".to_string()),
            port: env::var("PORT")
                .unwrap_or_else(|_| "8080".to_string())
                .parse()
                .context("Invalid PORT")?,
            database_url: env::var("DATABASE_URL").context("DATABASE_URL must be set")?,
            redis_url: env::var("REDIS_URL")
                .unwrap_or_else(|_| "redis://127.0.0.1:6379".to_string()),
            gemini_api_key: env::var("GEMINI_API_KEY").context("GEMINI_API_KEY must be set")?,
            gemini_model: env::var("GEMINI_MODEL")
                .unwrap_or_else(|_| "gemini-2.5-flash".to_string()),
            ocr_mode: OcrMode::from_str(&env::var("OCR_MODE").unwrap_or_else(|_| "auto".into())),
            tesseract_lang: env::var("TESSERACT_LANG").unwrap_or_else(|_| "eng".to_string()),
            storage_dir: PathBuf::from(
                env::var("STORAGE_DIR").unwrap_or_else(|_| "./storage".to_string()),
            ),
            fixtures_dir,
            seed_on_startup: env::var("SEED_ON_STARTUP")
                .unwrap_or_else(|_| "true".to_string())
                .eq_ignore_ascii_case("true"),
            worker_concurrency: env::var("WORKER_CONCURRENCY")
                .unwrap_or_else(|_| "4".to_string())
                .parse()
                .unwrap_or(4),
            lease_ttl_secs: env::var("LEASE_TTL_SECS")
                .unwrap_or_else(|_| "120".to_string())
                .parse()
                .unwrap_or(120),
            reconcile_interval_secs: env::var("RECONCILE_INTERVAL_SECS")
                .unwrap_or_else(|_| "5".to_string())
                .parse()
                .unwrap_or(5),
            expected_fields,
        })
    }
}
