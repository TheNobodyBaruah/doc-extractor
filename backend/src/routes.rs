use axum::{
    extract::{Multipart, Path, Query, State},
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use std::sync::Arc;
use uuid::Uuid;

use crate::config::Config;
use crate::db::{
    fetch_document, fetch_values_with_previous, fetch_version_summaries, get_progress_for_version,
};
use crate::error::{AppError, AppResult};
use crate::models::{
    DocumentDetailResponse, DocumentListItem, DocumentRow, DocumentVersionRow, ExtractedValueRow,
    ProgressCounts, ReviewRequest, UploadResponse,
};
use crate::queue::JobQueue;

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub queue: JobQueue,
    pub config: Arc<Config>,
}

pub fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/documents", get(list_documents).post(upload_document))
        .route("/documents/{id}", get(get_document))
        .route("/documents/{id}/versions", post(upload_new_version))
        .route("/documents/{id}/progress", get(get_document_progress))
        .route("/documents/{id}/retry", post(retry_extraction))
        .route("/values/{id}/review", post(review_value))
        .with_state(state)
}

async fn health() -> Json<serde_json::Value> {
    Json(serde_json::json!({ "status": "ok" }))
}

#[derive(Debug, Deserialize)]
struct VersionQuery {
    version: Option<i32>,
}

async fn list_documents(State(state): State<AppState>) -> AppResult<Json<Vec<DocumentListItem>>> {
    let docs = sqlx::query_as::<_, DocumentRow>("SELECT * FROM documents ORDER BY updated_at DESC")
        .fetch_all(&state.pool)
        .await?;

    let mut items = Vec::with_capacity(docs.len());
    for doc in docs {
        let ver = sqlx::query_as::<_, DocumentVersionRow>(
            "SELECT * FROM document_versions WHERE document_id = $1 AND version = $2",
        )
        .bind(&doc.id)
        .bind(doc.current_version)
        .fetch_optional(&state.pool)
        .await?;

        if let Some(v) = ver {
            let progress = get_progress_for_version(&state.pool, &doc.id, v.version, v.id).await?;
            items.push(DocumentListItem {
                id: doc.id,
                doc_type: doc.doc_type,
                title: doc.title,
                current_version: doc.current_version,
                status: v.status,
                error_message: v.error_message,
                progress,
                updated_at: doc.updated_at,
            });
        }
    }

    Ok(Json(items))
}

/// POST /documents — instant upload (multipart: `type`, optional `title`, `file`)
async fn upload_document(
    State(state): State<AppState>,
    mut multipart: Multipart,
) -> AppResult<(StatusCode, Json<UploadResponse>)> {
    let mut doc_type: Option<String> = None;
    let mut title: Option<String> = None;
    let mut file_bytes: Option<Vec<u8>> = None;
    let mut original_filename: Option<String> = None;

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| AppError::BadRequest(format!("Invalid multipart payload: {}", e)))?
    {
        let name = field.name().unwrap_or_default().to_string();
        match name.as_str() {
            "type" | "doc_type" => {
                doc_type = Some(
                    field
                        .text()
                        .await
                        .map_err(|e| AppError::BadRequest(e.to_string()))?
                        .trim()
                        .to_string(),
                );
            }
            "title" => {
                let t = field
                    .text()
                    .await
                    .map_err(|e| AppError::BadRequest(e.to_string()))?;
                if !t.trim().is_empty() {
                    title = Some(t.trim().to_string());
                }
            }
            "file" => {
                original_filename = field.file_name().map(|s| s.to_string());
                let data = field
                    .bytes()
                    .await
                    .map_err(|e| AppError::BadRequest(e.to_string()))?;
                file_bytes = Some(data.to_vec());
            }
            _ => {}
        }
    }

    let doc_type = doc_type.ok_or_else(|| AppError::BadRequest("Missing 'type' field".into()))?;
    if !state.config.expected_fields.contains_key(&doc_type) {
        return Err(AppError::BadRequest(format!(
            "Unsupported document type '{}'. Allowed: invoice, lease, market_report",
            doc_type
        )));
    }

    let bytes = file_bytes
        .filter(|b| !b.is_empty())
        .ok_or_else(|| AppError::BadRequest("Missing or empty PDF 'file'".into()))?;

    let doc_id = format!("doc-{}", Uuid::new_v4().simple());
    let doc_title = title.unwrap_or_else(|| {
        original_filename
            .clone()
            .unwrap_or_else(|| format!("{} ({})", doc_type, doc_id))
    });

    tokio::fs::create_dir_all(&state.config.storage_dir)
        .await
        .map_err(|e| AppError::Internal(e.into()))?;

    let sha = hex::encode(Sha256::digest(&bytes));
    let file_path = state.config.storage_dir.join(format!("{}_v1.pdf", doc_id));
    tokio::fs::write(&file_path, &bytes)
        .await
        .map_err(|e| AppError::Internal(e.into()))?;

    let mut tx = state.pool.begin().await?;

    sqlx::query(
        r#"
        INSERT INTO documents (id, doc_type, title, current_version)
        VALUES ($1, $2, $3, 1)
        "#,
    )
    .bind(&doc_id)
    .bind(&doc_type)
    .bind(&doc_title)
    .execute(&mut *tx)
    .await?;

    let (version_id,): (Uuid,) = sqlx::query_as(
        r#"
        INSERT INTO document_versions (document_id, version, file_path, file_sha256, status)
        VALUES ($1, 1, $2, $3, 'queued')
        RETURNING id
        "#,
    )
    .bind(&doc_id)
    .bind(file_path.to_string_lossy().to_string())
    .bind(&sha)
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;

    // Best-effort instant enqueue to Redis; reconciler catches it if Redis is momentarily down
    if let Err(e) = state.queue.enqueue(version_id).await {
        tracing::warn!(
            "Redis enqueue failed for {} (reconciler will retry): {}",
            version_id,
            e
        );
    }

    Ok((
        StatusCode::ACCEPTED,
        Json(UploadResponse {
            id: doc_id,
            version: 1,
            version_id,
            status: "queued".to_string(),
        }),
    ))
}

/// POST /documents/{id}/versions — upload revised PDF for an existing document
async fn upload_new_version(
    State(state): State<AppState>,
    Path(doc_id): Path<String>,
    mut multipart: Multipart,
) -> AppResult<(StatusCode, Json<UploadResponse>)> {
    let mut file_bytes: Option<Vec<u8>> = None;

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| AppError::BadRequest(format!("Invalid multipart payload: {}", e)))?
    {
        if field.name() == Some("file") {
            let data = field
                .bytes()
                .await
                .map_err(|e| AppError::BadRequest(e.to_string()))?;
            file_bytes = Some(data.to_vec());
        }
    }

    let bytes = file_bytes
        .filter(|b| !b.is_empty())
        .ok_or_else(|| AppError::BadRequest("Missing or empty PDF 'file'".into()))?;

    let sha = hex::encode(Sha256::digest(&bytes));

    let mut tx = state.pool.begin().await?;

    // Row-level lock on parent document prevents version number races
    let doc = sqlx::query_as::<_, DocumentRow>("SELECT * FROM documents WHERE id = $1 FOR UPDATE")
        .bind(&doc_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("Document '{}' not found", doc_id)))?;

    let next_version = doc.current_version + 1;

    tokio::fs::create_dir_all(&state.config.storage_dir)
        .await
        .map_err(|e| AppError::Internal(e.into()))?;
    let file_path = state
        .config
        .storage_dir
        .join(format!("{}_v{}.pdf", doc_id, next_version));
    tokio::fs::write(&file_path, &bytes)
        .await
        .map_err(|e| AppError::Internal(e.into()))?;

    // Supersede any older version still waiting in `queued` so the new version runs first.
    // Any older version already `extracting` finishes quietly into its own row without changing current_version.
    sqlx::query(
        r#"
        UPDATE document_versions
        SET status = 'superseded', updated_at = NOW()
        WHERE document_id = $1 AND status = 'queued'
        "#,
    )
    .bind(&doc_id)
    .execute(&mut *tx)
    .await?;

    sqlx::query("UPDATE documents SET current_version = $2, updated_at = NOW() WHERE id = $1")
        .bind(&doc_id)
        .bind(next_version)
        .execute(&mut *tx)
        .await?;

    let (version_id,): (Uuid,) = sqlx::query_as(
        r#"
        INSERT INTO document_versions (document_id, version, file_path, file_sha256, status)
        VALUES ($1, $2, $3, $4, 'queued')
        RETURNING id
        "#,
    )
    .bind(&doc_id)
    .bind(next_version)
    .bind(file_path.to_string_lossy().to_string())
    .bind(&sha)
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;

    if let Err(e) = state.queue.enqueue(version_id).await {
        tracing::warn!(
            "Redis enqueue failed for {} (reconciler will retry): {}",
            version_id,
            e
        );
    }

    Ok((
        StatusCode::ACCEPTED,
        Json(UploadResponse {
            id: doc_id,
            version: next_version,
            version_id,
            status: "queued".to_string(),
        }),
    ))
}

/// GET /documents/{id}?version=N — fetch current (or historical) version with values and parsed text
async fn get_document(
    State(state): State<AppState>,
    Path(doc_id): Path<String>,
    Query(query): Query<VersionQuery>,
) -> AppResult<Json<DocumentDetailResponse>> {
    let doc = fetch_document(&state.pool, &doc_id)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("Document '{}' not found", doc_id)))?;

    let target_version = query.version.unwrap_or(doc.current_version);

    let ver = sqlx::query_as::<_, DocumentVersionRow>(
        "SELECT * FROM document_versions WHERE document_id = $1 AND version = $2",
    )
    .bind(&doc_id)
    .bind(target_version)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| {
        AppError::NotFound(format!(
            "Version {} for document '{}' not found",
            target_version, doc_id
        ))
    })?;

    let values = fetch_values_with_previous(&state.pool, ver.id).await?;
    let progress = get_progress_for_version(&state.pool, &doc.id, ver.version, ver.id).await?;
    let versions = fetch_version_summaries(&state.pool, &doc.id).await?;

    Ok(Json(DocumentDetailResponse {
        id: doc.id,
        doc_type: doc.doc_type,
        title: doc.title,
        current_version: doc.current_version,
        selected_version: ver.version,
        version_id: ver.id,
        status: ver.status,
        ocr_engine: ver.ocr_engine,
        error_message: ver.error_message,
        attempt_count: ver.attempt_count,
        parsed_text: ver.parsed_text,
        values,
        progress,
        versions,
        updated_at: ver.updated_at,
    }))
}

/// GET /documents/{id}/progress?version=N
async fn get_document_progress(
    State(state): State<AppState>,
    Path(doc_id): Path<String>,
    Query(query): Query<VersionQuery>,
) -> AppResult<Json<ProgressCounts>> {
    let doc = fetch_document(&state.pool, &doc_id)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("Document '{}' not found", doc_id)))?;

    let target_version = query.version.unwrap_or(doc.current_version);

    let (version_id,): (Uuid,) =
        sqlx::query_as("SELECT id FROM document_versions WHERE document_id = $1 AND version = $2")
            .bind(&doc_id)
            .bind(target_version)
            .fetch_optional(&state.pool)
            .await?
            .ok_or_else(|| AppError::NotFound("Document version not found".into()))?;

    let progress =
        get_progress_for_version(&state.pool, &doc_id, target_version, version_id).await?;
    Ok(Json(progress))
}

/// POST /documents/{id}/retry?version=N — retry a failed extraction
async fn retry_extraction(
    State(state): State<AppState>,
    Path(doc_id): Path<String>,
    Query(query): Query<VersionQuery>,
) -> AppResult<(StatusCode, Json<UploadResponse>)> {
    let doc = fetch_document(&state.pool, &doc_id)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("Document '{}' not found", doc_id)))?;

    let target_version = query.version.unwrap_or(doc.current_version);

    let updated: Option<(Uuid,)> = sqlx::query_as(
        r#"
        UPDATE document_versions
        SET status = 'queued',
            error_message = NULL,
            locked_until = NULL,
            updated_at = NOW()
        WHERE document_id = $1
          AND version = $2
          AND status IN ('failed', 'superseded')
        RETURNING id
        "#,
    )
    .bind(&doc_id)
    .bind(target_version)
    .fetch_optional(&state.pool)
    .await?;

    let (version_id,) = updated.ok_or_else(|| {
        AppError::Conflict("Only failed or superseded versions can be retried".into())
    })?;

    let _ = state.queue.force_enqueue(version_id).await;

    Ok((
        StatusCode::ACCEPTED,
        Json(UploadResponse {
            id: doc_id,
            version: target_version,
            version_id,
            status: "queued".to_string(),
        }),
    ))
}

/// POST /values/{id}/review — approve as-is or correct (keeping extracted_value immutable beside corrected_value)
async fn review_value(
    State(state): State<AppState>,
    Path(value_id): Path<Uuid>,
    Json(payload): Json<ReviewRequest>,
) -> AppResult<Json<ExtractedValueRow>> {
    let action = payload.action.to_lowercase();
    let note = payload
        .note
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let updated = match action.as_str() {
        "approve" => {
            sqlx::query_as::<_, ExtractedValueRow>(
                r#"
                UPDATE extracted_values
                SET review_status = 'approved',
                    corrected_value = NULL,
                    review_note = $2,
                    reviewed_at = NOW(),
                    carried_over = FALSE,
                    updated_at = NOW()
                WHERE id = $1
                RETURNING *
                "#,
            )
            .bind(value_id)
            .bind(&note)
            .fetch_optional(&state.pool)
            .await?
        }
        "correct" => {
            let corrected = payload
                .corrected_value
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    AppError::BadRequest("corrected_value is required when action='correct'".into())
                })?;

            sqlx::query_as::<_, ExtractedValueRow>(
                r#"
                UPDATE extracted_values
                SET review_status = 'corrected',
                    corrected_value = $2,
                    review_note = $3,
                    reviewed_at = NOW(),
                    carried_over = FALSE,
                    updated_at = NOW()
                WHERE id = $1
                RETURNING *
                "#,
            )
            .bind(value_id)
            .bind(&corrected)
            .bind(&note)
            .fetch_optional(&state.pool)
            .await?
        }
        _ => {
            return Err(AppError::BadRequest(
                "Invalid action: must be 'approve' or 'correct'".into(),
            ));
        }
    };

    let row =
        updated.ok_or_else(|| AppError::NotFound(format!("Value '{}' not found", value_id)))?;
    Ok(Json(row))
}
