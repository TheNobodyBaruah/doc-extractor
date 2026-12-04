use anyhow::{Context, Result};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

use crate::config::Config;
use crate::queue::JobQueue;

#[derive(Debug, Deserialize)]
struct FixtureDocument {
    id: String,
    #[serde(rename = "type")]
    doc_type: String,
    title: String,
    versions: Vec<FixtureVersion>,
}

#[derive(Debug, Deserialize)]
struct FixtureVersion {
    version: i32,
    file: String,
}

pub async fn seed_fixtures_if_needed(
    pool: &PgPool,
    queue: &JobQueue,
    config: &Config,
) -> Result<()> {
    if !config.seed_on_startup {
        return Ok(());
    }

    let manifest_path = config.fixtures_dir.join("documents.json");
    if !manifest_path.exists() {
        tracing::warn!(
            "Fixtures manifest {:?} not found; skipping seed",
            manifest_path
        );
        return Ok(());
    }

    tokio::fs::create_dir_all(&config.storage_dir).await?;

    let raw = tokio::fs::read_to_string(&manifest_path)
        .await
        .with_context(|| format!("Failed to read {:?}", manifest_path))?;
    let docs: Vec<FixtureDocument> = serde_json::from_str(&raw)?;

    for doc in docs {
        // Check if already seeded
        let exists: Option<(String,)> = sqlx::query_as("SELECT id FROM documents WHERE id = $1")
            .bind(&doc.id)
            .fetch_optional(pool)
            .await?;

        if exists.is_some() {
            continue;
        }

        // Seed ONLY version 1 per assignment instructions
        let Some(v1) = doc.versions.iter().find(|v| v.version == 1) else {
            continue;
        };

        let src_path = config.fixtures_dir.join(&v1.file);
        if !src_path.exists() {
            tracing::warn!("Fixture PDF {:?} missing; skipping {}", src_path, doc.id);
            continue;
        }

        let bytes = tokio::fs::read(&src_path).await?;
        let sha = hex::encode(Sha256::digest(&bytes));
        let dest_filename = format!("{}_v1.pdf", doc.id);
        let dest_path = config.storage_dir.join(&dest_filename);
        tokio::fs::write(&dest_path, &bytes).await?;

        let mut tx = pool.begin().await?;

        sqlx::query(
            r#"
            INSERT INTO documents (id, doc_type, title, current_version)
            VALUES ($1, $2, $3, 1)
            ON CONFLICT (id) DO NOTHING
            "#,
        )
        .bind(&doc.id)
        .bind(&doc.doc_type)
        .bind(&doc.title)
        .execute(&mut *tx)
        .await?;

        let version_id: Option<(Uuid,)> = sqlx::query_as(
            r#"
            INSERT INTO document_versions (document_id, version, file_path, file_sha256, status)
            VALUES ($1, 1, $2, $3, 'queued')
            ON CONFLICT (document_id, version) DO NOTHING
            RETURNING id
            "#,
        )
        .bind(&doc.id)
        .bind(dest_path.to_string_lossy().to_string())
        .bind(&sha)
        .fetch_optional(&mut *tx)
        .await?;

        tx.commit().await?;

        if let Some((vid,)) = version_id {
            tracing::info!("Seeded fixture {} v1 (version_id={})", doc.id, vid);
            let _ = queue.enqueue(vid).await;
        }
    }

    Ok(())
}
