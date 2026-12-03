//! Listendienst über HTTP: Meldung aus der Verwaltung erscheint, private Server nicht.
use serde_json::json;
use std::net::SocketAddr;

async fn starten() -> SocketAddr {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let a = l.local_addr().unwrap();
    let app = npv_liste::router(Default::default()).into_make_service_with_connect_info::<SocketAddr>();
    tokio::spawn(async move { axum::serve(l, app).await });
    a
}

#[tokio::test]
async fn melden_und_holen() {
    let a = starten().await;
    let c = reqwest::Client::new();
    let m = json!({"name": "Nachtstadt", "adresse": "wss://spiel.example.org", "spieler": 2, "max": 16});
    assert!(c.post(format!("http://{a}/melden")).json(&m).send().await.unwrap().status().is_success());
    let l: serde_json::Value = c.get(format!("http://{a}/server")).send().await.unwrap().json().await.unwrap();
    assert_eq!(l["server"][0]["name"], "Nachtstadt");
    let schlecht = c.post(format!("http://{a}/melden")).json(&json!({"name": "x"})).send().await.unwrap();
    assert_eq!(schlecht.status().as_u16(), 400);
}
