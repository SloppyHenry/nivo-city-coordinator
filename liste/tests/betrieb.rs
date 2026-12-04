//! Web-Dashboard: Anmeldung mit Passwort + TOTP, Sitzung, CSRF, Herkunft, Host, Netze,
//! frischer Code fürs Löschen und Sicherheitsköpfe.
use npv_liste::betrieb::{self, zugang, Betrieb};
use npv_liste::zentrale::{App, Zentrale};
use reqwest::{header, Client, Response};
use serde_json::{json, Value};
use std::net::SocketAddr;

struct Lauf {
    adr: SocketAddr,
    app: App,
    geheimnis: zugang::Betreiber,
    passwort: String,
    _ordner: tempfile::TempDir,
}

async fn starten(erlaubt: &str) -> Lauf {
    let ordner = tempfile::tempdir().unwrap();
    let app = Zentrale::oeffnen_mit(ordner.path().to_str().unwrap(), "").unwrap();
    let (geheimnis, passwort) = zugang::neu(None);
    zugang::speichern(&npv_liste::db::sperre(&app.db), &geheimnis).unwrap();
    let b = Betrieb::neu(app.clone(), erlaubt, "").unwrap();
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let adr = l.local_addr().unwrap();
    let dienst = betrieb::router(b).into_make_service_with_connect_info::<SocketAddr>();
    tokio::spawn(async move { axum::serve(l, dienst).await });
    Lauf { adr, app, geheimnis, passwort, _ordner: ordner }
}

impl Lauf {
    /// Code für einen eigenen Zeitschritt (jeder Code gilt nur einmal).
    fn code(&self, versatz: i64) -> String {
        let roh = totp_rs::Secret::Encoded(self.geheimnis.totp.clone()).to_bytes().unwrap();
        let t = totp_rs::TOTP::new(totp_rs::Algorithm::SHA1, 6, 1, 30, roh, None, "x".into()).unwrap();
        t.generate((npv_liste::jetzt() + versatz * 30) as u64)
    }

    fn url(&self, pfad: &str) -> String {
        format!("http://{}{pfad}", self.adr)
    }

    fn post(&self, c: &Client, pfad: &str, v: Value) -> reqwest::RequestBuilder {
        c.post(self.url(pfad)).header(header::ORIGIN, format!("http://{}", self.adr)).json(&v)
    }
}

fn cookie(r: &Response) -> String {
    let s = r.headers()[header::SET_COOKIE].to_str().unwrap().to_string();
    assert!(s.contains("Secure") && s.contains("HttpOnly") && s.contains("SameSite=Strict"), "{s}");
    s.split(';').next().unwrap().to_string()
}

async fn json(r: Response) -> Value {
    r.json().await.unwrap_or_default()
}

#[tokio::test]
async fn anmeldung_sitzung_und_csrf() {
    let l = starten(betrieb::NUR_LOKAL).await;
    let c = Client::new();
    let r = c.get(l.url("/")).send().await.unwrap();
    let csp = r.headers()["content-security-policy"].to_str().unwrap().to_string();
    assert!(csp.contains("default-src 'none'") && csp.contains("frame-ancestors 'none'"));
    assert_eq!(r.headers()["x-frame-options"], "DENY");
    assert_eq!(c.get(l.url("/api/admin/status")).send().await.unwrap().status(), 401);

    let falsch = l.post(&c, "/api/anmelden", json!({"passwort": "falsch", "code": l.code(0)})).send().await.unwrap();
    assert_eq!(falsch.status(), 401);
    let ohne_code = l.post(&c, "/api/anmelden", json!({"passwort": l.passwort, "code": "000000"}));
    assert_eq!(ohne_code.send().await.unwrap().status(), 401);
    let r = l.post(&c, "/api/anmelden", json!({"passwort": l.passwort, "code": l.code(0)})).send().await.unwrap();
    assert_eq!(r.status(), 200);
    let keks = cookie(&r);
    assert!(keks.starts_with("__Host-nivo_betrieb="));
    let csrf = json(r).await["csrf"].as_str().unwrap().to_string();
    let nochmal = l.post(&c, "/api/anmelden", json!({"passwort": l.passwort, "code": l.code(0)}));
    assert_eq!(nochmal.send().await.unwrap().status(), 401, "Code schon verbraucht");

    let st = c.get(l.url("/api/admin/status")).header(header::COOKIE, &keks).send().await.unwrap();
    assert_eq!(st.status(), 200);
    assert!(json(st).await["server_ids"].is_array());
    let version = json!({"version": "1.2", "hinweis": "x"});
    let ohne = l.post(&c, "/api/admin/version", version.clone()).header(header::COOKIE, &keks);
    assert_eq!(ohne.send().await.unwrap().status(), 403, "ohne CSRF");
    let mit = l.post(&c, "/api/admin/version", version.clone()).header(header::COOKIE, &keks).header("x-csrf", &csrf);
    assert_eq!(mit.send().await.unwrap().status(), 200);
    let fremd = c
        .post(l.url("/api/admin/version"))
        .header(header::ORIGIN, "http://boese.example")
        .header(header::COOKIE, &keks)
        .header("x-csrf", &csrf)
        .json(&version);
    assert_eq!(fremd.send().await.unwrap().status(), 403, "fremde Herkunft");
    let formular = c
        .post(l.url("/api/admin/version"))
        .header(header::ORIGIN, format!("http://{}", l.adr))
        .header(header::COOKIE, &keks)
        .header("x-csrf", &csrf)
        .form(&[("version", "9")]);
    assert_eq!(formular.send().await.unwrap().status(), 415, "nur JSON");
    let rebinding =
        c.get(l.url("/api/admin/status")).header(header::HOST, "boese.example:80").header(header::COOKIE, &keks);
    assert_eq!(rebinding.send().await.unwrap().status(), 421);

    let aus = l.post(&c, "/api/abmelden", json!({})).header(header::COOKIE, &keks).header("x-csrf", &csrf);
    assert_eq!(aus.send().await.unwrap().status(), 200);
    let danach = c.get(l.url("/api/admin/status")).header(header::COOKIE, &keks).send().await.unwrap();
    assert_eq!(danach.status(), 401, "abgemeldet");
    let protokoll = npv_liste::db::protokoll(&npv_liste::db::sperre(&l.app.db), 50).unwrap();
    assert!(protokoll.iter().any(|z| z.art == "betrieb" && z.text.contains("POST /admin/version → 200")));
    assert!(protokoll.iter().any(|z| z.text.contains("Anmeldung am Web-Dashboard abgelehnt")));
}

#[tokio::test]
async fn loeschen_braucht_frischen_code_und_neueinrichtung_beendet_sitzungen() {
    let l = starten(betrieb::NUR_LOKAL).await;
    let c = Client::new();
    let id = npv_liste::db::anlegen(&npv_liste::db::sperre(&l.app.db), "Nova", "", "x", 0).unwrap().unwrap();
    let r = l.post(&c, "/api/anmelden", json!({"passwort": l.passwort, "code": l.code(-1)})).send().await.unwrap();
    let keks = cookie(&r);
    let csrf = json(r).await["csrf"].as_str().unwrap().to_string();
    let pfad = format!("/api/admin/konten/{id}/loeschen");
    let ohne = l.post(&c, &pfad, json!({})).header(header::COOKIE, &keks).header("x-csrf", &csrf);
    assert_eq!(ohne.send().await.unwrap().status(), 403, "ohne frischen Code");
    let alt =
        l.post(&c, &pfad, json!({})).header(header::COOKIE, &keks).header("x-csrf", &csrf).header("x-code", l.code(-1));
    assert_eq!(alt.send().await.unwrap().status(), 403, "schon benutzter Code");
    let mit =
        l.post(&c, &pfad, json!({})).header(header::COOKIE, &keks).header("x-csrf", &csrf).header("x-code", l.code(0));
    assert_eq!(mit.send().await.unwrap().status(), 200);

    let neu = zugang::neu(Some(&l.geheimnis)).0;
    zugang::speichern(&npv_liste::db::sperre(&l.app.db), &neu).unwrap();
    let st = c.get(l.url("/api/admin/status")).header(header::COOKIE, &keks).send().await.unwrap();
    assert_eq!(st.status(), 401, "neu eingerichtet: alte Sitzung verfällt");
}

#[tokio::test]
async fn fremde_netze_und_bremse() {
    let l = starten("10.0.0.0/8").await;
    let c = Client::new();
    assert_eq!(c.get(l.url("/")).send().await.unwrap().status(), 403, "localhost nicht erlaubt");
    let l = starten(betrieb::NUR_LOKAL).await;
    for _ in 0..5 {
        let r = l.post(&c, "/api/anmelden", json!({"passwort": "falsch", "code": "123456"})).send().await.unwrap();
        assert_eq!(r.status(), 401);
    }
    let r = l.post(&c, "/api/anmelden", json!({"passwort": l.passwort, "code": l.code(0)})).send().await.unwrap();
    assert_eq!(r.status(), 429, "nach 5 Fehlversuchen gebremst, auch mit richtigen Daten");
}
