//! Start des Listendienstes; Adresse aus `NPL_ADRESSE` (Standard 0.0.0.0:24570).
use std::net::SocketAddr;

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();
    let adresse = std::env::var("NPL_ADRESSE").unwrap_or_else(|_| "0.0.0.0:24570".into());
    let listener = match tokio::net::TcpListener::bind(&adresse).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("Fehler: {adresse}: {e}");
            std::process::exit(1);
        }
    };
    tracing::info!("Listendienst auf {adresse}");
    let app = npv_liste::router(Default::default()).into_make_service_with_connect_info::<SocketAddr>();
    if let Err(e) = axum::serve(listener, app).await {
        eprintln!("Fehler: {e}");
        std::process::exit(1);
    }
}
