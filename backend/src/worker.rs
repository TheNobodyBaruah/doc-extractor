use sqlx::PgPool;
use std::sync::Arc;
use std::time::Duration;
use uuid::Uuid;

use crate::config::Config;
use crate::extractor::run_extraction_for_version;
use crate::llm::GeminiClient;
use crate::models::DocumentVersionRow;
use crate::queue::JobQueue;

/// Single-instance startup recovery:
/// Immediately resets any `extracting` rows left behind by a prior crash/restart
/// and re-enqueues `queued` rows in case Redis was flushed before startup.
pub async fn recover_on_startup(pool: &PgPool, queue: &JobQueue) -> anyhow::Result<()> {
    // 1. Reset any rows that were mid-extraction when the previous process died
    let interrupted: Vec<(Uuid,)> = sqlx::query_as(
        r#"
        UPDATE document_versions
        SET status = 'queued',
            locked_until = NULL,
            updated_at = NOW()
        WHERE status = 'extracting'
        RETURNING id
        "#,
    )
    .fetch_all(pool)
    .await?;

    for (id,) in interrupted {
        tracing::warn!("Startup recovery reset interrupted job {} back to queued", id);
        if let Err(e) = queue.force_enqueue(id).await {
            tracing::error!("Startup recovery failed to re-enqueue job {}: {}", id, e);
        }
    }

    // 2. Immediately push any already-queued rows (handles FLUSHALL + restart without waiting for reconciler)
    let queued: Vec<(Uuid,)> = sqlx::query_as(
        r#"
        SELECT id
        FROM document_versions
        WHERE status = 'queued'
        ORDER BY created_at ASC
        "#,
    )
    .fetch_all(pool)
    .await?;

    for (id,) in queued {
        if let Err(e) = queue.enqueue(id).await {
            tracing::error!("Startup recovery failed to enqueue queued job {}: {}", id, e);
        }
    }

    Ok(())
}

pub fn spawn_background_workers(
    pool: PgPool,
    queue: JobQueue,
    config: Arc<Config>,
    gemini: Arc<GeminiClient>,
) {
    // 1. Spawn the Postgres -> Redis reconciler (recovers from Redis FLUSHALL / crashes)
    {
        let pool = pool.clone();
        let queue = queue.clone();
        let interval_secs = config.reconcile_interval_secs;
        tokio::spawn(async move {
            reconciler_loop(pool, queue, interval_secs).await;
        });
    }

    // 2. Spawn N concurrent extraction workers
    for worker_idx in 0..config.worker_concurrency {
        let pool = pool.clone();
        let queue = queue.clone();
        let config = config.clone();
        let gemini = gemini.clone();

        tokio::spawn(async move {
            tracing::info!("Extraction worker #{} started", worker_idx);
            worker_loop(worker_idx, pool, queue, config, gemini).await;
        });
    }
}

async fn reconciler_loop(pool: PgPool, queue: JobQueue, interval_secs: u64) {
    // Run an immediate sweep on startup so jobs interrupted before restart resume right away
    let mut first_run = true;

    loop {
        if !first_run {
            tokio::time::sleep(Duration::from_secs(interval_secs)).await;
        }
        first_run = false;

        // Step A: Reclaim expired leases (jobs that were `extracting` when a worker crashed or Redis flushed)
        let reclaimed: Result<Vec<(Uuid,)>, _> = sqlx::query_as(
            r#"
            UPDATE document_versions
            SET status = 'queued',
                locked_until = NULL,
                updated_at = NOW()
            WHERE status = 'extracting'
              AND (locked_until IS NULL OR locked_until < NOW())
            RETURNING id
            "#,
        )
        .fetch_all(&pool)
        .await;

        if let Ok(ids) = reclaimed {
            for (id,) in ids {
                tracing::warn!("Reconciler reclaimed stalled extracting job {}", id);
                if let Err(e) = queue.force_enqueue(id).await {
                    tracing::error!("Failed to re-enqueue reclaimed job {}: {}", id, e);
                }
            }
        }

        // Step B: Re-push any `queued` jobs older than 3s (survives Redis FLUSHALL or brief Redis outage)
        let pending_queued: Result<Vec<(Uuid,)>, _> = sqlx::query_as(
            r#"
            SELECT id
            FROM document_versions
            WHERE status = 'queued'
              AND updated_at < NOW() - INTERVAL '3 seconds'
            ORDER BY created_at ASC
            LIMIT 100
            "#,
        )
        .fetch_all(&pool)
        .await;

        if let Ok(ids) = pending_queued {
            for (id,) in ids {
                if let Err(e) = queue.enqueue(id).await {
                    tracing::error!(
                        "Reconciler failed to push queued job {} to Redis: {}",
                        id,
                        e
                    );
                }
            }
        }
    }
}

async fn worker_loop(
    worker_idx: usize,
    pool: PgPool,
    queue: JobQueue,
    config: Arc<Config>,
    gemini: Arc<GeminiClient>,
) {
    let mut conn: Option<redis::aio::MultiplexedConnection> = None;

    loop {
        if conn.is_none() {
            match queue.open_worker_connection().await {
                Ok(c) => {
                    tracing::debug!("Worker #{} connected to Redis", worker_idx);
                    conn = Some(c);
                }
                Err(err) => {
                    tracing::error!(
                        "Worker #{} failed to connect to Redis: {}. Retrying in 2s...",
                        worker_idx,
                        err
                    );
                    tokio::time::sleep(Duration::from_secs(2)).await;
                    continue;
                }
            }
        }

        let pop_result = match conn.as_mut() {
            Some(redis_conn) => queue.pop_blocking(redis_conn, 5.0).await,
            None => continue,
        };

        match pop_result {
            Ok(Some(version_id)) => {
                process_job(worker_idx, &pool, &queue, &config, &gemini, version_id).await;
            }
            Ok(None) => {
                // BRPOP timed out — keep the connection open and poll again
            }
            Err(err) => {
                tracing::error!(
                    "Worker #{} Redis error: {}. Dropping connection and backing off 2s...",
                    worker_idx,
                    err
                );
                conn = None;
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        }
    }
}

async fn process_job(
    worker_idx: usize,
    pool: &PgPool,
    queue: &JobQueue,
    config: &Config,
    gemini: &GeminiClient,
    version_id: Uuid,
) {
    // Atomically claim the job in Postgres (idempotency & concurrency guard)
    let claimed: Option<DocumentVersionRow> = match sqlx::query_as(
        r#"
        UPDATE document_versions
        SET status = 'extracting',
            attempt_count = attempt_count + 1,
            locked_until = NOW() + make_interval(secs => $2),
            error_message = NULL,
            updated_at = NOW()
        WHERE id = $1
          AND (
            status = 'queued'
            OR (status = 'extracting' AND (locked_until IS NULL OR locked_until < NOW()))
          )
        RETURNING *
        "#,
    )
    .bind(version_id)
    .bind(config.lease_ttl_secs as f64)
    .fetch_optional(pool)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(
                "Worker #{} DB claim error for {}: {}",
                worker_idx,
                version_id,
                e
            );
            return;
        }
    };

    let Some(version_row) = claimed else {
        tracing::debug!(
            "Worker #{} skipped version {} (already extracted, active, or superseded)",
            worker_idx,
            version_id
        );
        queue.ack_cleanup(version_id).await;
        return;
    };

    tracing::info!(
        "Worker #{} extracting doc={} version={} (attempt #{})",
        worker_idx,
        version_row.document_id,
        version_row.version,
        version_row.attempt_count
    );

    if let Err(err) = run_extraction_for_version(pool, config, gemini, &version_row).await {
        tracing::error!(
            "Worker #{} extraction failed for doc={} v{}: {:?}",
            worker_idx,
            version_row.document_id,
            version_row.version,
            err
        );

        // Failure is a persisted, visible, retryable state — never a silent exception
        let _ = sqlx::query(
            r#"
            UPDATE document_versions
            SET status = 'failed',
                error_message = $2,
                locked_until = NULL,
                updated_at = NOW()
            WHERE id = $1 AND status = 'extracting'
            "#,
        )
        .bind(version_row.id)
        .bind(format!("{:#}", err))
        .execute(pool)
        .await;
    } else {
        tracing::info!(
            "Worker #{} completed extraction for doc={} v{}",
            worker_idx,
            version_row.document_id,
            version_row.version
        );
    }

    queue.ack_cleanup(version_id).await;
}
