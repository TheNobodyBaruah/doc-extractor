use sqlx::{postgres::PgPoolOptions, PgPool};
use uuid::Uuid;

use crate::models::{
    DocumentRow, DocumentVersionRow, ExtractedValueResponse, ExtractedValueRow,
    PreviousValueSnapshot, ProgressCounts, VersionSummary,
};

pub async fn init_pool(database_url: &str) -> anyhow::Result<PgPool> {
    let pool = PgPoolOptions::new()
        .max_connections(20)
        .connect(database_url)
        .await?;

    sqlx::migrate!("./migrations").run(&pool).await?;
    Ok(pool)
}

pub async fn get_progress_for_version(
    pool: &PgPool,
    document_id: &str,
    version: i32,
    version_id: Uuid,
) -> Result<ProgressCounts, sqlx::Error> {
    let row: (i64, i64, i64, i64, i64, i64) = sqlx::query_as(
        r#"
        SELECT
            COUNT(*)::BIGINT AS total,
            COUNT(*) FILTER (WHERE review_status = 'pending')::BIGINT AS pending,
            COUNT(*) FILTER (WHERE review_status = 'approved')::BIGINT AS approved,
            COUNT(*) FILTER (WHERE review_status = 'corrected')::BIGINT AS corrected,
            COUNT(*) FILTER (WHERE carried_over = TRUE)::BIGINT AS carried_over,
            COUNT(*) FILTER (WHERE is_gap = TRUE)::BIGINT AS gaps
        FROM extracted_values
        WHERE document_version_id = $1
        "#,
    )
    .bind(version_id)
    .fetch_one(pool)
    .await?;

    Ok(ProgressCounts {
        document_id: document_id.to_string(),
        version,
        total: row.0,
        pending: row.1,
        approved: row.2,
        corrected: row.3,
        carried_over: row.4,
        gaps: row.5,
    })
}

pub async fn fetch_values_with_previous(
    pool: &PgPool,
    version_id: Uuid,
) -> Result<Vec<ExtractedValueResponse>, sqlx::Error> {
    let rows = sqlx::query_as::<_, ExtractedValueRow>(
        r#"
        SELECT *
        FROM extracted_values
        WHERE document_version_id = $1
        ORDER BY created_at ASC, field_name ASC
        "#,
    )
    .bind(version_id)
    .fetch_all(pool)
    .await?;

    let mut result = Vec::with_capacity(rows.len());

    for row in rows {
        let previous_value = if let Some(prev_id) = row.previous_value_id {
            let prev: Option<(
                Uuid,
                i32,
                Option<String>,
                Option<String>,
                String,
                Option<String>,
                Option<String>,
                bool,
            )> = sqlx::query_as(
                r#"
                SELECT
                    ev.id,
                    dv.version,
                    ev.extracted_value,
                    ev.corrected_value,
                    ev.review_status,
                    ev.review_note,
                    ev.evidence_quote,
                    ev.is_gap
                FROM extracted_values ev
                JOIN document_versions dv ON dv.id = ev.document_version_id
                WHERE ev.id = $1
                "#,
            )
            .bind(prev_id)
            .fetch_optional(pool)
            .await?;

            prev.map(|p| PreviousValueSnapshot {
                id: p.0,
                version: p.1,
                extracted_value: p.2,
                corrected_value: p.3,
                review_status: p.4,
                review_note: p.5,
                evidence_quote: p.6,
                is_gap: p.7,
            })
        } else {
            None
        };

        let effective_value = match row.review_status.as_str() {
            "corrected" => row.corrected_value.clone(),
            _ => row.extracted_value.clone(),
        };

        result.push(ExtractedValueResponse {
            id: row.id,
            field_name: row.field_name,
            field_type: row.field_type,
            extracted_value: row.extracted_value,
            effective_value,
            evidence_quote: row.evidence_quote,
            is_gap: row.is_gap,
            gap_reason: row.gap_reason,
            review_status: row.review_status,
            corrected_value: row.corrected_value,
            review_note: row.review_note,
            reviewed_at: row.reviewed_at,
            carried_over: row.carried_over,
            previous_value,
        });
    }

    Ok(result)
}

pub async fn fetch_version_summaries(
    pool: &PgPool,
    document_id: &str,
) -> Result<Vec<VersionSummary>, sqlx::Error> {
    let rows = sqlx::query_as::<_, DocumentVersionRow>(
        r#"
        SELECT *
        FROM document_versions
        WHERE document_id = $1
        ORDER BY version DESC
        "#,
    )
    .bind(document_id)
    .fetch_all(pool)
    .await?;

    Ok(rows
        .into_iter()
        .map(|v| VersionSummary {
            id: v.id,
            version: v.version,
            status: v.status,
            ocr_engine: v.ocr_engine,
            error_message: v.error_message,
            attempt_count: v.attempt_count,
            created_at: v.created_at,
        })
        .collect())
}

pub async fn fetch_document(
    pool: &PgPool,
    document_id: &str,
) -> Result<Option<DocumentRow>, sqlx::Error> {
    sqlx::query_as::<_, DocumentRow>("SELECT * FROM documents WHERE id = $1")
        .bind(document_id)
        .fetch_optional(pool)
        .await
}
