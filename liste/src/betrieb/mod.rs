//! Web-Dashboard für den Betreiber (`NPL_WEB`, Standard aus). Gleiche Funktionen wie das
//! Terminal-Dashboard, aber mit eigener Anmeldung: erzeugtes Passwort + TOTP-Pflicht
//! (`npv-liste betreiber`), Sitzung an Adresse gebunden, Prüfungen in [`wache`].
//!
//! | Weg | Zweck |
//! |---|---|
//! | `GET /`, `/betrieb.js`, `/betrieb.css` | Oberfläche (im Programm eingebaut) |
//! | `GET /api/zustand` | `{eingerichtet}` ohne Anmeldung |
//! | `POST /api/anmelden` | `{passwort, code}` → Cookie + `{csrf}` |
//! | `GET /api/ich` | `{csrf, ablauf}` der laufenden Sitzung |
//! | `POST /api/abmelden` | Sitzung beenden |
//! | `/api/admin/…` | alle Wege aus [`crate::admin`]; Konto löschen braucht zusätzlich `X-Code` |
pub mod einrichten;
pub mod sitzung;
pub mod wache;
pub mod zugang;

use crate::zentrale::App;
use crate::{db, jetzt};
use axum::extract::{ConnectInfo, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use serde::Deserialize;
use serde_json::json;
use sitzung::{Sitzung, Sitzungen};
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use wache::Netz;

/// `__Host-`: nur mit `Secure`, ohne `Domain`, Pfad `/` (Browser setzen es sonst nicht).
pub const COOKIE: &str = "__Host-nivo_betrieb";
/// Standard für `NPL_WEB_ERLAUBT`: nur der eigene Rechner.
pub const NUR_LOKAL: &str = "127.0.0.0/8,::1/128";

pub struct Betrieb {
    pub app: App,
    pub sitzungen: Mutex<Sitzungen>,
    /// Adressen, die überhaupt etwas bekommen (`NPL_WEB_ERLAUBT`).
    pub erlaubt: Vec<Netz>,
    /// Weitere erlaubte Host-Köpfe außer localhost (`NPL_WEB_HOSTS`, z. B. hinter HTTPS).
    pub hosts: Vec<String>,
}

impl Betrieb {
    pub fn neu(app: App, erlaubt: &str, hosts: &str) -> Result<Arc<Betrieb>, String> {
        Ok(Arc::new(Betrieb {
            app,
            sitzungen: Mutex::new(Sitzungen::default()),
            erlaubt: Netz::liste(erlaubt)?,
            hosts: hosts.split(',').map(str::trim).filter(|h| !h.is_empty()).map(String::from).collect(),
        }))
    }

    /// Aus der Umgebung (`NPL_WEB_ERLAUBT`, `NPL_WEB_HOSTS`).
    pub fn aus_umgebung(app: App) -> Result<Arc<Betrieb>, String> {
        let var = |k: &str, s: &str| std::env::var(k).unwrap_or_else(|_| s.into());
        Self::neu(app, &var("NPL_WEB_ERLAUBT", NUR_LOKAL), &var("NPL_WEB_HOSTS", ""))
    }

    fn sitzungen(&self) -> std::sync::MutexGuard<'_, Sitzungen> {
        self.sitzungen.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Gültige Sitzung zum Cookie dieser Anfrage.
    pub fn sitzung(&self, k: &HeaderMap, ip: IpAddr) -> Option<Sitzung> {
        let token = wache::cookie(k)?;
        let version = zugang::laden(&db::sperre(&self.app.db)).map(|b| b.version);
        self.sitzungen().pruefen(&token, ip, version, jetzt())
    }
}

/// Vergleich ohne Zeitverrat.
pub fn gleich(a: &str, b: &str) -> bool {
    use subtle::ConstantTimeEq;
    a.len() == b.len() && bool::from(a.as_bytes().ct_eq(b.as_bytes()))
}

pub fn router(b: Arc<Betrieb>) -> Router {
    let api = Router::new()
        .route("/api/zustand", get(zustand))
        .route("/api/anmelden", post(anmelden))
        .route("/api/ich", get(ich))
        .route("/api/abmelden", post(abmelden))
        .with_state(b.clone());
    Router::new()
        .route("/", get(|| async { datei("text/html; charset=utf-8", include_str!("../../web/betrieb/index.html")) }))
        .route("/betrieb.js", get(|| async { datei("text/javascript", include_str!("../../web/betrieb/betrieb.js")) }))
        .route("/betrieb.css", get(|| async { datei("text/css", include_str!("../../web/betrieb/betrieb.css")) }))
        .route("/bild/nivo_logo.svg", get(|| async { datei("image/svg+xml", include_str!("../../web/betrieb/bild/nivo_logo.svg")) }))
        .route("/bild/nivo_icon.svg", get(|| async { datei("image/svg+xml", include_str!("../../web/betrieb/bild/nivo_icon.svg")) }))
        .route("/schrift/{name}", get(schrift))
        .merge(api)
        .nest("/api", crate::admin::router(b.app.clone()))
        .fallback(|| async { (StatusCode::NOT_FOUND, Json(json!({"text": "Nicht gefunden."}))) })
        .layer(axum::extract::DefaultBodyLimit::max(16 * 1024))
        .layer(axum::middleware::from_fn_with_state(b, wache::wache))
}

fn datei(art: &'static str, inhalt: &'static str) -> Response {
    ([(header::CONTENT_TYPE, art)], inhalt).into_response()
}

/// Eingebaute Schriften (IBM Plex, OFL), wie im Spiel und in der Server-Verwaltung.
async fn schrift(axum::extract::Path(name): axum::extract::Path<String>) -> Response {
    let daten: &'static [u8] = match name.as_str() {
        "IBMPlexSans-Regular.ttf" => include_bytes!("../../web/betrieb/schrift/IBMPlexSans-Regular.ttf"),
        "IBMPlexSans-Medium.ttf" => include_bytes!("../../web/betrieb/schrift/IBMPlexSans-Medium.ttf"),
        "IBMPlexMono-Regular.ttf" => include_bytes!("../../web/betrieb/schrift/IBMPlexMono-Regular.ttf"),
        "IBMPlexMono-Medium.ttf" => include_bytes!("../../web/betrieb/schrift/IBMPlexMono-Medium.ttf"),
        _ => return (StatusCode::NOT_FOUND, Json(json!({"text": "Nicht gefunden."}))).into_response(),
    };
    ([(header::CONTENT_TYPE, "font/ttf")], daten).into_response()
}

async fn zustand(State(b): State<Arc<Betrieb>>) -> Json<serde_json::Value> {
    Json(json!({"eingerichtet": zugang::laden(&db::sperre(&b.app.db)).is_some()}))
}

#[derive(Deserialize)]
struct Anmeldung {
    passwort: String,
    code: String,
}

fn cookie_kopf(wert: &str, loeschen: bool) -> HeaderValue {
    let alter = if loeschen { "; Max-Age=0" } else { "" };
    let t = format!("{COOKIE}={wert}; Path=/; Secure; HttpOnly; SameSite=Strict{alter}");
    HeaderValue::from_str(&t).unwrap_or(HeaderValue::from_static(""))
}

const FALSCH: &str = "Passwort oder Code falsch.";

async fn anmelden(
    State(b): State<Arc<Betrieb>>,
    ConnectInfo(von): ConnectInfo<SocketAddr>,
    Json(a): Json<Anmeldung>,
) -> Response {
    let (ip, t) = (von.ip().to_canonical(), jetzt());
    if b.sitzungen().gebremst(ip, t) {
        return (StatusCode::TOO_MANY_REQUESTS, Json(json!({"text": "Zu viele Fehlversuche. Bitte später erneut."})))
            .into_response();
    }
    let gespeichert = zugang::laden(&db::sperre(&b.app.db));
    // Hash immer rechnen (auch ohne Zugang), außerhalb der Datenbanksperre.
    let hash = gespeichert.as_ref().map_or_else(|| b.app.attrappe.clone(), |g| g.hash.clone());
    let passwort = a.passwort.chars().take(200).collect::<String>();
    let pw_ok = tokio::task::spawn_blocking(move || zugang::passt(&passwort, &hash)).await.unwrap_or(false);
    let c = db::sperre(&b.app.db);
    let ok = gespeichert.is_some() && pw_ok && zugang::verbrauchen(&c, &a.code, t);
    let version = zugang::laden(&c).map_or(0, |g| g.version);
    if !ok {
        db::protokollieren(&c, "betrieb", &format!("Anmeldung am Web-Dashboard abgelehnt ({ip})"), t);
        drop(c);
        b.sitzungen().fehlschlag(ip, t);
        return (StatusCode::UNAUTHORIZED, Json(json!({"text": FALSCH}))).into_response();
    }
    db::protokollieren(&c, "betrieb", &format!("Anmeldung am Web-Dashboard ({ip})"), t);
    drop(c);
    let (token, csrf) = b.sitzungen().neu(ip, version, t);
    ([(header::SET_COOKIE, cookie_kopf(&token, false))], Json(json!({"csrf": csrf}))).into_response()
}

async fn ich(Extension(s): Extension<Sitzung>) -> Json<serde_json::Value> {
    let ablauf = (s.letzte + sitzung::LEERLAUF).min(s.start + sitzung::HOECHSTENS);
    Json(json!({"csrf": s.csrf, "ablauf": ablauf, "ip": s.ip.to_string()}))
}

async fn abmelden(State(b): State<Arc<Betrieb>>, kopf: HeaderMap, Extension(s): Extension<Sitzung>) -> Response {
    if let Some(token) = wache::cookie(&kopf) {
        b.sitzungen().beenden(&token);
    }
    db::protokollieren(&db::sperre(&b.app.db), "betrieb", &format!("Abmeldung vom Web-Dashboard ({})", s.ip), jetzt());
    ([(header::SET_COOKIE, cookie_kopf("", true))], Json(json!({"ok": true}))).into_response()
}
