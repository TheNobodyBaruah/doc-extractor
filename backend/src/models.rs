use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct DocumentRow {
    pub id: String,
    pub doc_type: String,
    pub title: String,
    pub current_version: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct DocumentVersionRow {
    pub id: Uuid,
    pub document_id: String,
    pub version: i32,
    pub file_path: String,
    pub file_sha256: String,
    pub status: String,
    pub parsed_text: Option<String>,
    pub ocr_engine: Option<String>,
    pub llm_prompt: Option<String>,
    pub llm_raw_response: Option<String>,
    pub error_message: Option<String>,
    pub attempt_count: i32,
    pub locked_until: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct ExtractedValueRow {
    pub id: Uuid,
    pub document_version_id: Uuid,
    pub field_name: String,
    pub field_type: String,
    pub extracted_value: Option<String>,
    pub evidence_quote: Option<String>,
    pub evidence_normalized: Option<String>,
    pub is_gap: bool,
    pub gap_reason: Option<String>,
    pub review_status: String,
    pub corrected_value: Option<String>,
    pub review_note: Option<String>,
    pub reviewed_at: Option<DateTime<Utc>>,
    pub carried_over: bool,
    pub carried_from_value_id: Option<Uuid>,
    pub previous_value_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PreviousValueSnapshot {
    pub id: Uuid,
    pub version: i32,
    pub extracted_value: Option<String>,
    pub corrected_value: Option<String>,
    pub review_status: String,
    pub review_note: Option<String>,
    pub evidence_quote: Option<String>,
    pub is_gap: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExtractedValueResponse {
    pub id: Uuid,
    pub field_name: String,
    pub field_type: String,
    pub extracted_value: Option<String>,
    pub effective_value: Option<String>,
    pub evidence_quote: Option<String>,
    pub is_gap: bool,
    pub gap_reason: Option<String>,
    pub review_status: String,
    pub corrected_value: Option<String>,
    pub review_note: Option<String>,
    pub reviewed_at: Option<DateTime<Utc>>,
    pub carried_over: bool,
    pub previous_value: Option<PreviousValueSnapshot>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ProgressCounts {
    pub document_id: String,
    pub version: i32,
    pub total: i64,
    pub pending: i64,
    pub approved: i64,
    pub corrected: i64,
    pub carried_over: i64,
    pub gaps: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct VersionSummary {
    pub id: Uuid,
    pub version: i32,
    pub status: String,
    pub ocr_engine: Option<String>,
    pub error_message: Option<String>,
    pub attempt_count: i32,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DocumentListItem {
    pub id: String,
    pub doc_type: String,
    pub title: String,
    pub current_version: i32,
    pub status: String,
    pub error_message: Option<String>,
    pub progress: ProgressCounts,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DocumentDetailResponse {
    pub id: String,
    pub doc_type: String,
    pub title: String,
    pub current_version: i32,
    pub selected_version: i32,
    pub version_id: Uuid,
    pub status: String,
    pub ocr_engine: Option<String>,
    pub error_message: Option<String>,
    pub attempt_count: i32,
    pub parsed_text: Option<String>,
    pub values: Vec<ExtractedValueResponse>,
    pub progress: ProgressCounts,
    pub versions: Vec<VersionSummary>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
pub struct ReviewRequest {
    /// "approve" or "correct"
    pub action: String,
    pub corrected_value: Option<String>,
    pub note: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct UploadResponse {
    pub id: String,
    pub version: i32,
    pub version_id: Uuid,
    pub status: String,
}
