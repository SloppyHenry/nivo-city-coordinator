//! Öffentliche Schnittstelle: Serverliste und zentrale Konten.
//!
//! | Weg | Zweck |
//! |---|---|
//! | `GET /server`, `POST /melden` | Serverliste (siehe `lib.rs`) |
//! | `POST /konto/registrieren` | `{name, email?, passwort}` → `{token}` |
//! | `POST /konto/anmelden` | `{name, passwort}` (Name oder E-Mail) → `{token}` |
//! | `POST /konto/erneuern` | `{token}` → `{token}` |
//! | `GET /schluessel` | öffentlicher Ed25519-Schlüssel (Base64url) für die Spielserver |
//! | `GET /sperren` | IDs der global gesperrten Konten |
use crate::konten::{self, Nein};
use crate::zentrale::App;
use crate::{db, jetzt, token};
use axum::extract::{ConnectInfo, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Value};
use std::net::SocketAddr;

type Antwort = (StatusCode, Json<Value>);

pub fn router(app: App) -> Router {
    let konten = Router::new()
        .route("/konto/registrieren", post(registrieren))
        .route("/konto/anmelden", post(anmelden))
        .route("/konto/erneuern", post(erneuern))
        .route("/schluessel", get(schluessel))
        .route("/sperren", get(sperren))
        .layer(axum::extract::DefaultBodyLimit::max(4096))
        .with_state(app.clone());
    crate::router(app.liste.clone()).merge(konten)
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

async fn registrieren(
    State(a): State<App>,
    ConnectInfo(von): ConnectInfo<SocketAddr>,
    Json(v): Json<Value>,
) -> Antwort {
    if !a.darf(&von.ip().to_string(), jetzt()) {
        return gebremst();
    }
    let (n, e, p) =
        (feld(&v, "name").to_string(), feld(&v, "email").to_string(), v["passwort"].as_str().unwrap_or("").to_string());
    blockierend(move || konten::registrieren(&a, &n, &e, &p, jetzt())).await
}

async fn anmelden(State(a): State<App>, ConnectInfo(von): ConnectInfo<SocketAddr>, Json(v): Json<Value>) -> Antwort {
    if !a.darf(&von.ip().to_string(), jetzt()) {
        return gebremst();
    }
    let (n, p) = (feld(&v, "name").to_string(), v["passwort"].as_str().unwrap_or("").to_string());
    blockierend(move || konten::anmelden(&a, &n, &p, jetzt())).await
}

async fn erneuern(State(a): State<App>, Json(v): Json<Value>) -> Antwort {
    antwort(konten::erneuern(&a, feld(&v, "token"), jetzt()))
}

async fn schluessel(State(a): State<App>) -> Json<Value> {
    Json(json!({"art": "ed25519", "schluessel": token::oeffentlich_b64(&a.schluessel)}))
}

async fn sperren(State(a): State<App>) -> Json<Value> {
    let ids = db::gesperrte(&db::sperre(&a.db), jetzt()).unwrap_or_default();
    Json(json!({"gesperrt": ids}))
}
