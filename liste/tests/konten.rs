//! Zentrale Konten über HTTP: registrieren, anmelden, Token prüfen, sperren, Server sperren.
use npv_liste::zentrale::{App, Zentrale};
use serde_json::{json, Value};
use std::net::SocketAddr;

async fn starten() -> (SocketAddr, SocketAddr, App, tempfile::TempDir) {
    let ordner = tempfile::tempdir().unwrap();
    let app = Zentrale::oeffnen(ordner.path().to_str().unwrap()).unwrap();
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let la = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (a, b) = (l.local_addr().unwrap(), la.local_addr().unwrap());
    let dienst = npv_liste::api::router(app.clone()).into_make_service_with_connect_info::<SocketAddr>();
    tokio::spawn(async move { axum::serve(l, dienst).await });
    let admin = npv_liste::admin::router(app.clone());
    tokio::spawn(async move { axum::serve(la, admin).await });
    (a, b, app, ordner)
}

async fn post(c: &reqwest::Client, url: String, v: Value) -> (u16, Value) {
    let r = c.post(url).json(&v).send().await.unwrap();
    (r.status().as_u16(), r.json().await.unwrap_or_default())
}

#[tokio::test]
async fn konto_ablauf_mit_sperre() {
    let (a, admin, app, _o) = starten().await;
    let c = reqwest::Client::new();
    let neu = json!({"name": "Nova", "email": "nova@example.org", "passwort": "geheim123", "datenschutz": true});
    let (code, r) = post(&c, format!("http://{a}/konto/registrieren"), neu.clone()).await;
    assert_eq!(code, 200, "{r}");
    assert_eq!(post(&c, format!("http://{a}/konto/registrieren"), neu).await.0, 409, "Name vergeben");
    let falsch = json!({"name": "nova", "passwort": "falsch123"});
    assert_eq!(post(&c, format!("http://{a}/konto/anmelden"), falsch).await.0, 401);
    let (code, r) =
        post(&c, format!("http://{a}/konto/anmelden"), json!({"name": "nova@example.org", "passwort": "geheim123"}))
            .await;
    assert_eq!(code, 200);
    let token = r["token"].as_str().unwrap().to_string();
    let i = npv_liste::token::pruefen(&app.schluessel.verifying_key(), &token, npv_liste::jetzt()).unwrap();
    assert_eq!(i.name, "Nova");

    let k: Value = c.get(format!("http://{admin}/admin/konten?q=nov")).send().await.unwrap().json().await.unwrap();
    let id = k["konten"][0]["id"].as_i64().unwrap();
    assert_eq!(
        post(&c, format!("http://{admin}/admin/konten/{id}/sperren"), json!({"tage": 3, "grund": "Cheats"})).await.0,
        200
    );
    let (code, r) = post(&c, format!("http://{a}/konto/erneuern"), json!({"token": token})).await;
    assert_eq!(code, 401, "alte Tokens gelten nach der Sperre nicht mehr: {r}");
    let (code, r) =
        post(&c, format!("http://{a}/konto/anmelden"), json!({"name": "Nova", "passwort": "geheim123"})).await;
    assert_eq!(code, 403);
    assert!(r["text"].as_str().unwrap().contains("Cheats"));
    let s: Value = c.get(format!("http://{a}/sperren")).send().await.unwrap().json().await.unwrap();
    assert_eq!(s["gesperrt"], json!([id]));
    assert_eq!(post(&c, format!("http://{admin}/admin/konten/{id}/entsperren"), json!({})).await.0, 200);
    assert_eq!(
        post(&c, format!("http://{a}/konto/anmelden"), json!({"name": "Nova", "passwort": "geheim123"})).await.0,
        200
    );
    let st: Value = c.get(format!("http://{admin}/admin/status")).send().await.unwrap().json().await.unwrap();
    assert_eq!(
        (st["konten"].as_i64(), st["gesperrt"].as_i64(), st["fehlversuche_24h"].as_i64()),
        (Some(1), Some(0), Some(1))
    );
}

#[tokio::test]
async fn schlechte_eingaben_und_server_sperre() {
    let (a, admin, _app, _o) = starten().await;
    let c = reqwest::Client::new();
    for v in [
        json!({"name": "x", "passwort": "geheim123"}),
        json!({"name": "Gut", "passwort": "kurz"}),
        json!({"name": "Gut", "email": "kaputt", "passwort": "geheim123"}),
    ] {
        assert_eq!(post(&c, format!("http://{a}/konto/registrieren"), v).await.0, 400);
    }
    let m = json!({"name": "Böse", "adresse": "wss://boese.example.org", "spieler": 1, "max": 8});
    assert_eq!(post(&c, format!("http://{a}/melden"), m.clone()).await.0, 200);
    assert_eq!(
        post(
            &c,
            format!("http://{admin}/admin/server/sperren"),
            json!({"adresse": "wss://boese.example.org", "grund": "Phishing"})
        )
        .await
        .0,
        200
    );
    let l: Value = c.get(format!("http://{a}/server")).send().await.unwrap().json().await.unwrap();
    assert_eq!(l["server"], json!([]), "gesperrter Server fliegt sofort raus");
    assert_eq!(post(&c, format!("http://{a}/melden"), m).await.0, 403);
    let k: Value = c.get(format!("http://{a}/schluessel")).send().await.unwrap().json().await.unwrap();
    assert_eq!(k["schluessel"].as_str().unwrap().len(), 43);
}

#[tokio::test]
async fn datenschutz_auskunft_loeschen_sichern() {
    let (a, admin, app, _o) = starten().await;
    let c = reqwest::Client::new();
    let hinweis = c.get(format!("http://{a}/datenschutz")).send().await.unwrap().text().await.unwrap();
    assert!(hinweis.contains("Datenschutzhinweis"));
    let ohne = json!({"name": "Kira", "email": "kira@example.org", "passwort": "geheim123"});
    assert_eq!(post(&c, format!("http://{a}/konto/registrieren"), ohne).await.0, 400, "ohne Zustimmung");
    let mit = json!({"name": "Kira", "email": "kira@example.org", "passwort": "geheim123", "datenschutz": true});
    assert_eq!(post(&c, format!("http://{a}/konto/registrieren"), mit).await.0, 200);
    let zugang = json!({"name": "Kira", "passwort": "geheim123"});
    let (code, r) = post(&c, format!("http://{a}/konto/auskunft"), zugang.clone()).await;
    assert_eq!(code, 200, "{r}");
    assert_eq!(r["konto"]["email"], "kira@example.org");
    assert!(r["datenschutz_bestaetigt"].as_i64().unwrap() > 0);
    assert!(r.to_string().find("argon2id$").is_none(), "kein Hash in der Auskunft");
    let (code, r) = post(&c, format!("http://{admin}/admin/sichern"), json!({})).await;
    assert_eq!(code, 200, "{r}");
    assert!(std::path::Path::new(&format!("{}/sicherung/koordinator.db", app.daten)).exists());
    assert_eq!(
        post(&c, format!("http://{a}/konto/loeschen"), json!({"name": "Kira", "passwort": "falsch123"})).await.0,
        401
    );
    assert_eq!(post(&c, format!("http://{a}/konto/loeschen"), zugang.clone()).await.0, 200);
    let p: Value = c.get(format!("http://{admin}/admin/protokoll")).send().await.unwrap().json().await.unwrap();
    assert!(!p.to_string().contains("Kira"), "Name aus dem Protokoll entfernt: {p}");
    assert_eq!(post(&c, format!("http://{a}/konto/anmelden"), zugang).await.0, 401, "Konto weg");
}
