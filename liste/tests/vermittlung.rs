//! Vermittlung über HTTP: Server meldet sich signiert an, Spieler löst den Code auf,
//! Code neu würfeln, Sperre über die Verwaltung, Zugangsprüfung des Relays.
use ed25519_dalek::{Signer, SigningKey};
use npv_liste::vermittlung::{id_normal, signiertext};
use npv_liste::zentrale::Zentrale;
use serde_json::{json, Value};
use std::net::SocketAddr;

async fn starten() -> (SocketAddr, SocketAddr, tempfile::TempDir) {
    let ordner = tempfile::tempdir().unwrap();
    let app = Zentrale::oeffnen(ordner.path().to_str().unwrap()).unwrap();
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let la = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (a, b) = (l.local_addr().unwrap(), la.local_addr().unwrap());
    let dienst = npv_liste::api::router(app.clone()).into_make_service_with_connect_info::<SocketAddr>();
    tokio::spawn(async move { axum::serve(l, dienst).await });
    let admin = npv_liste::admin::router(app);
    tokio::spawn(async move { axum::serve(la, admin).await });
    (a, b, ordner)
}

async fn post(c: &reqwest::Client, url: String, v: Value) -> (u16, Value) {
    let r = c.post(url).json(&v).send().await.unwrap();
    (r.status().as_u16(), r.json().await.unwrap_or_default())
}

async fn signiert(c: &reqwest::Client, a: SocketAddr, k: &SigningKey, zweck: &str, mut v: Value) -> (u16, Value) {
    let id = id_normal(&hex::encode(k.verifying_key().as_bytes())).unwrap();
    let (_, h) = post(c, format!("http://{a}/v1/server/herausforderung"), json!({})).await;
    let n = h["nonce"].as_str().unwrap().to_string();
    let s = k.sign(signiertext(zweck, &n, &id).as_bytes());
    v["id"] = json!(id);
    v["nonce"] = json!(n);
    v["signatur"] = json!(hex::encode(s.to_bytes()));
    post(c, format!("http://{a}/v1/server/{zweck}"), v).await
}

#[tokio::test]
async fn anmelden_aufloesen_sperren() {
    let (a, admin, _o) = starten().await;
    let c = reqwest::Client::new();
    let k = SigningKey::from_bytes(&[3u8; 32]);
    let id = id_normal(&hex::encode(k.verifying_key().as_bytes())).unwrap();
    let meldung = json!({"name": "Hinterhof", "adressen": ["192.168.1.5:40000"], "passwort": true, "oeffentlich": true, "spieler": 2, "max": 8});
    let (code, r) = signiert(&c, a, &k, "anmelden", meldung.clone()).await;
    assert_eq!(code, 200, "{r}");
    let einladung = r["code"].as_str().unwrap().to_string();
    assert!(einladung.starts_with("NIVO-"));

    let r: Value = c.get(format!("http://{a}/v1/aufloesen/{einladung}")).send().await.unwrap().json().await.unwrap();
    assert_eq!(r["id"], json!(id));
    assert_eq!(r["online"], json!(true));
    assert_eq!(r["relay"], json!("https://relay.nivo-game.de"), "Standard-Relay");
    let l: Value = c.get(format!("http://{a}/server")).send().await.unwrap().json().await.unwrap();
    assert_eq!(l["server"][0]["adresse"], json!(format!("nivo://join/{id}")), "öffentlich in der Liste");

    let (_, r) = signiert(&c, a, &k, "code_neu", json!({})).await;
    let neu = r["code"].as_str().unwrap().to_string();
    assert_ne!(neu, einladung);
    let alt = c.get(format!("http://{a}/v1/aufloesen/{einladung}")).send().await.unwrap();
    assert_eq!(alt.status().as_u16(), 404);

    let hex_id = hex::encode(k.verifying_key().as_bytes());
    let zugang = |id: String| {
        let c = c.clone();
        async move {
            let r = c.post(format!("http://{a}/v1/relay/zugang")).header("X-Iroh-Endpoint-Id", id).send().await;
            r.unwrap().text().await.unwrap()
        }
    };
    assert_eq!(zugang(hex_id.clone()).await, "true");
    let (code, _) =
        post(&c, format!("http://{admin}/admin/server/sperren"), json!({"adresse": hex_id, "grund": "Spam"})).await;
    assert_eq!(code, 200);
    assert_eq!(zugang(hex_id.clone()).await, "false", "gesperrt: Relay leitet nicht weiter");
    assert_eq!(c.get(format!("http://{a}/v1/aufloesen/{neu}")).send().await.unwrap().status().as_u16(), 404);
    assert_eq!(signiert(&c, a, &k, "anmelden", meldung).await.0, 403);
    let st: Value = c.get(format!("http://{admin}/admin/status")).send().await.unwrap().json().await.unwrap();
    assert_eq!(st["gesperrte_server"][0][0], json!(id));
    post(&c, format!("http://{admin}/admin/server/entsperren"), json!({"adresse": id})).await;
    assert_eq!(zugang(hex_id).await, "true");
}

#[tokio::test]
async fn falsche_signatur_abgelehnt() {
    let (a, _, _o) = starten().await;
    let c = reqwest::Client::new();
    let (_, h) = post(&c, format!("http://{a}/v1/server/herausforderung"), json!({})).await;
    let k = SigningKey::from_bytes(&[4u8; 32]);
    let id = id_normal(&hex::encode(k.verifying_key().as_bytes())).unwrap();
    let s = k.sign(b"etwas anderes");
    let v = json!({"id": id, "nonce": h["nonce"], "signatur": hex::encode(s.to_bytes())});
    assert_eq!(post(&c, format!("http://{a}/v1/server/anmelden"), v).await.0, 401);
    let unbekannt = c.get(format!("http://{a}/v1/aufloesen/NIVO-2222-2222")).send().await.unwrap();
    assert_eq!(unbekannt.status().as_u16(), 404);
}
