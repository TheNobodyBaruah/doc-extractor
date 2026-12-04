use anyhow::Result;
use redis::aio::MultiplexedConnection;
use redis::AsyncCommands;
use uuid::Uuid;

pub const EXTRACTION_QUEUE_KEY: &str = "doc_extract:queue";
pub const ENQUEUED_SET_KEY: &str = "doc_extract:enqueued";

#[derive(Clone)]
pub struct JobQueue {
    client: redis::Client,
}

impl JobQueue {
    pub fn new(redis_url: &str) -> Result<Self> {
        let client = redis::Client::open(redis_url)?;
        Ok(Self { client })
    }

    /// Open a dedicated connection for a single blocking worker (`BRPOP`).
    /// Do not share this connection with non-blocking commands like `enqueue`.
    pub async fn open_worker_connection(&self) -> Result<MultiplexedConnection> {
        let conn = self.client.get_multiplexed_async_connection().await?;
        Ok(conn)
    }

    /// Push a version ID to Redis deduplicated by an ephemeral set.
    /// If Redis is flushed or restarted, the Postgres reconciler will re-enqueue pending rows.
    pub async fn enqueue(&self, version_id: Uuid) -> Result<()> {
        let mut conn = self.client.get_multiplexed_async_connection().await?;
        let id_str = version_id.to_string();

        let added: i32 = conn.sadd(ENQUEUED_SET_KEY, &id_str).await?;
        if added == 1 {
            let _: () = conn.lpush(EXTRACTION_QUEUE_KEY, &id_str).await?;
        }
        Ok(())
    }

    /// Force push (used by retry and reconciler when a job needs re-queuing even if key lingered).
    pub async fn force_enqueue(&self, version_id: Uuid) -> Result<()> {
        let mut conn = self.client.get_multiplexed_async_connection().await?;
        let id_str = version_id.to_string();

        let _: () = conn.sadd(ENQUEUED_SET_KEY, &id_str).await?;
        let _: () = conn.lpush(EXTRACTION_QUEUE_KEY, &id_str).await?;
        Ok(())
    }

    /// Blocking pop reusing the worker's dedicated Redis connection.
    pub async fn pop_blocking(
        &self,
        conn: &mut MultiplexedConnection,
        timeout_secs: f64,
    ) -> Result<Option<Uuid>> {
        let popped: Option<(String, String)> = conn
            .brpop(EXTRACTION_QUEUE_KEY, timeout_secs)
            .await?;

        if let Some((_key, val)) = popped {
            let _: () = conn.srem(ENQUEUED_SET_KEY, &val).await.unwrap_or(());
            let parsed = Uuid::parse_str(&val)?;
            return Ok(Some(parsed));
        }
        Ok(None)
    }

    /// Mark a version as finished in Redis dedupe set (best effort).
    pub async fn ack_cleanup(&self, version_id: Uuid) {
        if let Ok(mut conn) = self.client.get_multiplexed_async_connection().await {
            let _: Result<(), _> = conn.srem(ENQUEUED_SET_KEY, version_id.to_string()).await;
        }
    }
}
