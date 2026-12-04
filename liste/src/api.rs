//! Öffentliche Schnittstelle: Serverliste und zentrale Konten.
//!
//! | Weg | Zweck |
//! |---|---|
//! | `GET /server` | Serverliste (siehe `lib.rs`) |
//! | `POST /melden` | Meldung eines Servers; Antwort nennt die neueste Version und einen Hinweis |
//! | `GET /version` | neueste Version und Hinweis (vom Betreiber im Dashboard gesetzt) |
//! | `POST /konto/registrieren` | `{name, email?, passwort, datenschutz: true, server?}` → `{token}` |
//! | `POST /konto/anmelden` | `{name, passwort, server}` (Name oder E-Mail) → `{token}` nur für `server` (`ws(s)://…` oder `nivo://join/<id>`) |
//! | `POST /konto/erneuern` | `{token}` → `{token}` für denselben Server |
//! | `POST /konto/vergessen` | `{name}` (Name oder E-Mail) → Code per Mail; Antwort immer gleich, 503 ohne E-Mail-Zugang |
//! | `POST /konto/zuruecksetzen` | `{name, code, passwort}` → neues Passwort, alle Tokens verfallen |
//! | `GET /datenschutz` | Datenschutzhinweis (Text); Registrieren verlangt `datenschutz: true` |
//! | `POST /konto/auskunft` | `{name, passwort}` → alle gespeicherten Daten zum Konto |
//! | `POST /konto/loeschen` | `{name, passwort}` → Konto endgültig löschen |
//! | `GET /schluessel` | öffentlicher Ed25519-Schlüssel (Base64url) für die Spielserver |
//! | `/v1/…` | Server-IDs, Einladungscodes, Auflösung (siehe `v1.rs`) |
//! | `GET /sperren` | `{gesperrt: [id], versionen: {id: v}}`: gesperrte Konten, aktuelle Kontoversionen |
use crate::absender::Absender;
use crate::konten::{self, Nein};
use crate::zentrale::App;
use crate::{db, jetzt, token};
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Value};

type Antwort = (StatusCode, Json<Value>);

pub fn router(app: App) -> Router {
    let konten = Router::new()
        .route("/konto/registrieren", post(registrieren))
        .route("/konto/anmelden", post(anmelden))
        .route("/konto/erneuern", post(erneuern))
        .route("/konto/vergessen", post(vergessen))
        .route("/konto/zuruecksetzen", post(zuruecksetzen))
        .route("/konto/auskunft", post(auskunft))
        .route("/konto/loeschen", post(loeschen))
        .route("/datenschutz", get(|| async { crate::datenschutz::hinweis() }))
        .route("/schluessel", get(schluessel))
        .route("/sperren", get(sperren))
        .layer(axum::extract::DefaultBodyLimit::max(4096))
        .route("/melden", post(melden))
        .route("/version", get(version))
        .with_state(app.clone());
    let liste =
        Router::new().route("/server", get(server)).route("/health", get(|| async { "ok" })).with_state(app.clone());
    liste.merge(konten).merge(crate::v1::router(app))
}

/// Serverliste: gemeldete Adressen und öffentliche Server mit ID (`nivo://join/<id>`).
async fn server(State(a): State<App>) -> impl axum::response::IntoResponse {
    let t = jetzt();
    let mut alle = a.liste.lock().unwrap_or_else(|e| e.into_inner()).alle(t);
    alle.extend(a.vermittlung().oeffentliche(t));
    alle.sort_by(|x, y| y.spieler.cmp(&x.spieler).then(x.name.cmp(&y.name)));
    ([(axum::http::header::CACHE_CONTROL, crate::CACHE)], Json(json!({"server": alle})))
}

fn feld<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("").trim()
}

fn antwort(r: Result<String, Nein>) -> Antwort {
    match r {
        Ok(t) => (StatusCode::OK, Json(json!({"token": t, "laufzeit": token::LAUFZEIT}))),
        Err(Nein(code, text)) => {
            (StatusCode::from_u16(code).unwrap_or(StatusCode::BAD_REQUEST), Json(json!({"text": text})))
        }
    }
}

fn gebremst() -> Antwort {
    (StatusCode::TOO_MANY_REQUESTS, Json(json!({"text": "zu viele Versuche, bitte warten"})))
}

/// Argon2 ist teuer: außerhalb der Tokio-Arbeiter rechnen.
async fn blockierend(f: impl FnOnce() -> Result<String, Nein> + Send + 'static) -> Antwort {
    antwort(tokio::task::spawn_blocking(f).await.unwrap_or_else(|_| Err(Nein(500, "Fehler".into()))))
}

async fn registrieren(State(a): State<App>, Absender(von): Absender, Json(v): Json<Value>) -> Antwort {
    if !a.darf(&von, jetzt()) {
        return gebremst();
    }
    let (n, e, p) =
        (feld(&v, "name").to_string(), feld(&v, "email").to_string(), v["passwort"].as_str().unwrap_or("").to_string());
    let ja = v["datenschutz"].as_bool() == Some(true);
    let server = feld(&v, "server").to_string();
    blockierend(move || konten::registrieren(&a, &n, &e, &p, ja, &server, jetzt())).await
}

async fn anmelden(State(a): State<App>, Absender(von): Absender, Json(v): Json<Value>) -> Antwort {
    if !a.darf(&von, jetzt()) {
        return gebremst();
    }
    let (n, p) = (feld(&v, "name").to_string(), v["passwort"].as_str().unwrap_or("").to_string());
    let server = feld(&v, "server").to_string();
    blockierend(move || konten::anmelden(&a, &n, &p, &server, jetzt())).await
}

/// „Passwort vergessen“: Code per E-Mail. Antwortet immer gleich (kein Verrat, ob es das
/// Konto gibt); ohne eingerichtete E-Mail 503.
async fn vergessen(State(a): State<App>, Absender(von): Absender, Json(v): Json<Value>) -> Antwort {
    if !a.darf(&von, jetzt()) {
        return gebremst();
    }
    let zugang = crate::mail::laden(&db::sperre(&a.db));
    if !zugang.eingerichtet() {
        let t = "Zurücksetzen per E-Mail ist hier nicht eingerichtet. Bitte an den Betreiber wenden.";
        return (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"text": t})));
    }
    if let Some((k, code)) = crate::ruecksetzen::vergessen(&a, feld(&v, "name"), jetzt()) {
        mail_im_hintergrund(a.clone(), zugang, k, code);
    }
    (StatusCode::OK, Json(json!({"ok": true, "text": crate::ruecksetzen::GESENDET})))
}

/// Mail mit Code verschicken; Fehler landen im Protokoll (ohne Zugangsdaten).
pub fn mail_im_hintergrund(a: App, zugang: crate::mail::Zugang, k: db::Konto, code: String) {
    tokio::spawn(async move {
        let text = crate::mail::ruecksetz_text(&k.name, &code);
        if let Err(e) = crate::mail::senden(&zugang, &k.email, "Nivo City: neues Passwort", &text).await {
            db::protokollieren(
                &db::sperre(&a.db),
                "fehler",
                &format!("Mail an {} fehlgeschlagen: {e}", k.name),
                jetzt(),
            );
        }
    });
}

async fn zuruecksetzen(State(a): State<App>, Absender(von): Absender, Json(v): Json<Value>) -> Antwort {
    if !a.darf(&von, jetzt()) {
        return gebremst();
    }
    let (n, c, p) =
        (feld(&v, "name").to_string(), feld(&v, "code").to_string(), v["passwort"].as_str().unwrap_or("").to_string());
    let r = tokio::task::spawn_blocking(move || crate::ruecksetzen::zuruecksetzen(&a, &n, &c, &p, jetzt())).await;
    match r.unwrap_or_else(|_| Err(Nein(500, "Fehler".into()))) {
        Ok(()) => (StatusCode::OK, Json(json!({"ok": true, "text": "Passwort geändert. Bitte neu anmelden."}))),
        Err(n) => fehler(n),
    }
}

async fn erneuern(State(a): State<App>, Json(v): Json<Value>) -> Antwort {
    antwort(konten::erneuern(&a, feld(&v, "token"), jetzt()))
}

async fn schluessel(State(a): State<App>) -> Json<Value> {
    Json(json!({"art": "ed25519", "schluessel": token::oeffentlich_b64(&a.schluessel)}))
}

async fn sperren(State(a): State<App>) -> Json<Value> {
    let c = db::sperre(&a.db);
    let ids = db::gesperrte(&c, jetzt()).unwrap_or_default();
    let versionen: serde_json::Map<String, Value> =
        db::versionen(&c).unwrap_or_default().into_iter().map(|(id, v)| (id.to_string(), json!(v))).collect();
    Json(json!({"gesperrt": ids, "versionen": versionen}))
}

/// Name und Passwort aus der Anfrage, sofern die IP noch versuchen darf.
fn zugang(a: &App, von: &str, v: &Value) -> Option<(String, String)> {
    a.darf(von, jetzt()).then(|| (feld(v, "name").to_string(), v["passwort"].as_str().unwrap_or("").to_string()))
}

fn fehler(Nein(code, text): Nein) -> Antwort {
    (StatusCode::from_u16(code).unwrap_or(StatusCode::BAD_REQUEST), Json(json!({"text": text})))
}

async fn auskunft(State(a): State<App>, Absender(von): Absender, Json(v): Json<Value>) -> Antwort {
    let Some((n, p)) = zugang(&a, &von, &v) else { return gebremst() };
    let r = tokio::task::spawn_blocking(move || crate::datenschutz::auskunft(&a, &n, &p, jetzt())).await;
    match r.unwrap_or_else(|_| Err(Nein(500, "Fehler".into()))) {
        Ok(daten) => (StatusCode::OK, Json(daten)),
        Err(n) => fehler(n),
    }
}

async fn loeschen(State(a): State<App>, Absender(von): Absender, Json(v): Json<Value>) -> Antwort {
    let Some((n, p)) = zugang(&a, &von, &v) else { return gebremst() };
    let r = tokio::task::spawn_blocking(move || crate::datenschutz::loeschen(&a, &n, &p, jetzt())).await;
    match r.unwrap_or_else(|_| Err(Nein(500, "Fehler".into()))) {
        Ok(()) => (StatusCode::OK, Json(json!({"ok": true, "text": "Konto gelöscht"}))),
        Err(n) => fehler(n),
    }
}

/// Neueste Version und Hinweis für die Server-Verwaltungen.
pub fn veroeffentlichung(a: &App) -> Value {
    let c = db::sperre(&a.db);
    json!({"neueste_version": db::einstellung(&c, "neueste_version"), "hinweis": db::einstellung(&c, "hinweis")})
}

async fn version(State(a): State<App>) -> Json<Value> {
    Json(veroeffentlichung(&a))
}

async fn melden(State(a): State<App>, Absender(von): Absender, Json(v): Json<Value>) -> Antwort {
    match crate::melden_mit(&a.liste, &von, &v) {
        Ok((neu, e)) => {
            db::version_merken(&db::sperre(&a.db), &e.adresse, &e.version, jetzt());
            let mut antwort = json!({"ok": true, "token": neu});
            if let (Some(o), Value::Object(p)) = (antwort.as_object_mut(), veroeffentlichung(&a)) {
                o.extend(p);
            }
            (StatusCode::OK, Json(antwort))
        }
        Err(crate::Ablehnung(code, t)) => {
            (StatusCode::from_u16(code).unwrap_or(StatusCode::BAD_REQUEST), Json(json!({"text": t})))
        }
    }
}
