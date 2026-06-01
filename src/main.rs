mod auth;
mod cli;
mod config;
mod fs_utils;
mod logger;
mod server;
mod thumbs;

use auth::Sessions;
use clap::Parser;
use cli::Cli;
use config::Config;
use server::AppState;
use std::net::SocketAddr;
use std::sync::Arc;

#[tokio::main]
async fn main() {
    let cli = Cli::parse();

    let config = match Config::resolve(cli) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("servethis: could not resolve configuration: {e}");
            std::process::exit(1);
        }
    };

    let cache_dir = config::cache_dir()
        .unwrap_or_else(|| std::env::temp_dir().join("servethis").join("cache"));
    let _ = std::fs::create_dir_all(&cache_dir);

    let addr: SocketAddr = match format!("{}:{}", config.host, config.port).parse() {
        Ok(a) => a,
        Err(_) => {
            eprintln!(
                "servethis: invalid host or port: {}:{}",
                config.host, config.port
            );
            std::process::exit(1);
        }
    };

    let state = AppState {
        config: Arc::new(config.clone()),
        sessions: Arc::new(Sessions::new()),
        cache_dir,
    };

    let app = server::build_router(state);

    let listener = match tokio::net::TcpListener::bind(addr).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("servethis: could not bind to {addr}: {e}");
            std::process::exit(1);
        }
    };

    logger::print_banner(&config, &addr);

    let server = axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal());

    if let Err(e) = server.await {
        eprintln!("servethis: server error: {e}");
        std::process::exit(1);
    }
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
    println!("\nservethis: shutting down");
}
