use auditsense_server::analyzer::SemanticEngine;
use auditsense_server::auth::load_or_create_jwt_secret;
use auditsense_server::build_router;
use auditsense_server::security::{allowed_origins_from_env, RateLimiter};
use auditsense_server::store::{base_data_dir, SqliteStore};
use auditsense_server::AppState;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

fn find_dist_dir() -> Option<PathBuf> {
    if let Ok(env_dir) = std::env::var("AUDITSENSE_DIST_DIR") {
        let p = PathBuf::from(env_dir);
        if p.join("index.html").exists() {
            return Some(p);
        }
    }
    for candidate in ["crates/web/dist", "dist", "../web/dist"] {
        let p = PathBuf::from(candidate);
        if p.join("index.html").exists() {
            return Some(p);
        }
    }
    None
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt::init();

    if std::env::args().any(|a| a == "--warmup") {
        tokio::task::spawn_blocking(SemanticEngine::initialize)
            .await
            .expect("Warmup task panicked")
            .expect("Failed to warm up SemanticEngine");
        tracing::info!("AuditSense SemanticEngine warmup complete.");
        return;
    }

    let data_dir = base_data_dir();
    let jwt_secret =
        load_or_create_jwt_secret(&data_dir).expect("Failed to initialize local JWT secret");
    let store = SqliteStore::load_or_init_at(&data_dir).expect("Failed to initialize SqliteStore");

    let engine = tokio::task::spawn_blocking(SemanticEngine::initialize)
        .await
        .expect("Engine initialization task panicked")
        .expect("Failed to initialize SemanticEngine");

    let state = AppState {
        engine: Some(Arc::new(Mutex::new(engine))),
        store: Arc::new(Mutex::new(store)),
        jwt_secret,
    };

    let allowed_origins = allowed_origins_from_env();
    let rate_limiter = RateLimiter::from_env();
    let dist_dir = find_dist_dir();

    if dist_dir.is_none() {
        tracing::warn!("No built frontend dist/ found; serving API status at / (use Trunk on 127.0.0.1:8080 for dev)");
    }

    let app = build_router(state, allowed_origins, rate_limiter, dist_dir);

    let host = std::env::var("HOST").unwrap_or_else(|_| "127.0.0.1".to_string());
    let port = std::env::var("PORT").unwrap_or_else(|_| "8000".to_string());
    let addr = format!("{host}:{port}");
    tracing::info!("AuditSense Rust server listening on http://{addr}");

    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .expect("Failed to bind TCP listener");
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .expect("Server failed");
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        } else {
            std::future::pending::<()>().await;
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    tracing::info!("Shutdown signal received; draining AuditSense server.");
}
