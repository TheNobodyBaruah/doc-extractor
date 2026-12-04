mod config;
mod db;
mod error;
mod extractor;
mod llm;
mod models;
mod ocr;
mod queue;
mod routes;
mod seed;
mod worker;

use axum::extract::DefaultBodyLimit;
use std::net::SocketAddr;
use std::sync::Arc;
use tower_http::cors::{Any, CorsLayer};
use tower_http::trace::TraceLayer;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

use crate::config::Config;
use crate::llm::GeminiClient;
use crate::queue::JobQueue;
use crate::routes::{build_router, AppState};
use crate::seed::seed_fixtures_if_needed;
use crate::worker::{recover_on_startup, spawn_background_workers};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let config = Arc::new(Config::from_env()?);

    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,doc_extractor=debug".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    tracing::info!("Connecting to PostgreSQL and running migrations...");
    let pool = db::init_pool(&config.database_url).await?;

    tracing::info!("Initializing Redis job queue...");
    let queue = JobQueue::new(&config.redis_url)?;

    let gemini = Arc::new(GeminiClient::new(
        config.gemini_api_key.clone(),
        config.gemini_model.clone(),
    ));

    // Immediately recover any jobs interrupted by a crash/restart or wiped by Redis FLUSHALL
    recover_on_startup(&pool, &queue).await?;

    // Seed version 1 of fixtures idempotently
    seed_fixtures_if_needed(&pool, &queue, &config).await?;

    // Start background extraction workers + Postgres->Redis reconciler
    spawn_background_workers(pool.clone(), queue.clone(), config.clone(), gemini);

    let state = AppState {
        pool,
        queue,
        config: config.clone(),
    };

    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    let app = build_router(state)
        .layer(DefaultBodyLimit::max(25 * 1024 * 1024)) // 25 MB max PDF upload
        .layer(cors)
        .layer(TraceLayer::new_for_http());

    let addr: SocketAddr = format!("{}:{}", config.host, config.port).parse()?;
    tracing::info!("Axum server listening on http://{}", addr);

    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;

    Ok(())
}
