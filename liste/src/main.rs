//! Start des Koordinators. Umgebung:
//! `NPL_ADRESSE` (öffentlich, Standard 0.0.0.0:24570), `NPL_ADMIN` (Dashboard, Standard
//! 127.0.0.1:24571), `NPL_DATEN` (Datenbank und Schlüssel, Standard `daten`),
//! `NPL_SICHERUNG` (Ordner für die tägliche Sicherung, 14 Stände; leer = aus).
use std::net::SocketAddr;

fn beenden(t: String) -> ! {
    eprintln!("Fehler: {t}");
    std::process::exit(1);
}

async fn binden(adresse: &str) -> tokio::net::TcpListener {
    tokio::net::TcpListener::bind(adresse).await.unwrap_or_else(|e| beenden(format!("{adresse}: {e}")))
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();
    let var = |k: &str, s: &str| std::env::var(k).unwrap_or_else(|_| s.into());
    let (adresse, admin) = (var("NPL_ADRESSE", "0.0.0.0:24570"), var("NPL_ADMIN", "127.0.0.1:24571"));
    let app = npv_liste::zentrale::Zentrale::oeffnen(&var("NPL_DATEN", "daten")).unwrap_or_else(|e| beenden(e));
    let (oeffentlich, verwaltung) = (binden(&adresse).await, binden(&admin).await);
    tracing::info!("Koordinator auf {adresse}, Verwaltung auf {admin}");
    // Gemeldete Adressen selbst prüfen (NPL_PRUEFEN=0 schaltet ab, NPL_PRIVAT_ERLAUBT=1 für LAN).
    if var("NPL_PRUEFEN", "1") != "0" {
        app.liste.lock().unwrap_or_else(|e| e.into_inner()).pruefen = true;
        let (liste, db) = (app.liste.clone(), app.clone());
        let privat = var("NPL_PRIVAT_ERLAUBT", "0") == "1";
        tokio::spawn(npv_liste::pruefung::schleife(liste, privat, move |t| {
            npv_liste::db::protokollieren(&npv_liste::db::sperre(&db.db), "pruefung", t, npv_liste::jetzt());
        }));
    }
    let messer = app.clone();
    tokio::spawn(async move {
        loop {
            messer.messen(npv_liste::jetzt());
            tokio::time::sleep(std::time::Duration::from_secs(60)).await;
        }
    });
    if let Ok(wurzel) = std::env::var("NPL_SICHERUNG") {
        let sicherer = app.clone();
        tokio::spawn(async move {
            loop {
                match npv_liste::datenschutz::sichern_nach(&sicherer, &wurzel, 14, npv_liste::jetzt()) {
                    Ok(stand) => tracing::info!("Sicherung: {stand}"),
                    Err(e) => tracing::error!("Sicherung fehlgeschlagen: {e}"),
                }
                tokio::time::sleep(std::time::Duration::from_secs(86400)).await;
            }
        });
    }
    let admin_app = npv_liste::admin::router(app.clone());
    tokio::spawn(async move { axum::serve(verwaltung, admin_app).await });
    let dienst = npv_liste::api::router(app).into_make_service_with_connect_info::<SocketAddr>();
    if let Err(e) = axum::serve(oeffentlich, dienst).await {
        beenden(e.to_string());
    }
}
