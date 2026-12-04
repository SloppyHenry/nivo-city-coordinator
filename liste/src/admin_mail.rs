//! Verwaltung: E-Mail-Zugang (SMTP) und Zurücksetzen-Mail für ein Konto.
//!
//! | Weg | Zweck |
//! |---|---|
//! | `GET /admin/mail` | Zugang ohne Passwort, `{…, passwort_gesetzt}` |
//! | `POST /admin/mail` | Zugang speichern; leeres Passwort behält das bisherige |
//! | `POST /admin/mail/test` | `{an}` → Testmail, Antwort nennt den Fehler |
//! | `POST /admin/konten/{id}/zuruecksetzen` | Code-Mail an das Konto (wie „Passwort vergessen“) |
use crate::mail::{self, Zugang};
use crate::zentrale::App;
use crate::{db, jetzt};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

type Antwort = (StatusCode, Json<Value>);

pub fn router() -> Router<App> {
    Router::new()
        .route("/admin/mail", get(lesen).post(speichern))
        .route("/admin/mail/test", post(testen))
        .route("/admin/konten/{id}/zuruecksetzen", post(konto))
}

fn antwort(code: StatusCode, t: &str) -> Antwort {
    (code, Json(json!({"text": t})))
}

async fn lesen(State(a): State<App>) -> Json<Value> {
    let z = mail::laden(&db::sperre(&a.db));
    let mut v = serde_json::to_value(&z).unwrap_or_default();
    v["passwort_gesetzt"] = json!(!z.passwort.is_empty());
    v["eingerichtet"] = json!(z.eingerichtet());
    Json(v)
}

async fn speichern(State(a): State<App>, Json(z): Json<Zugang>) -> Antwort {
    let c = db::sperre(&a.db);
    match mail::speichern(&c, &z) {
        Ok(()) => {
            db::protokollieren(&c, "betrieb", &format!("E-Mail-Zugang geändert (Host {})", z.host), jetzt());
            antwort(StatusCode::OK, "gespeichert")
        }
        Err(e) => antwort(StatusCode::BAD_REQUEST, &e),
    }
}

#[derive(Deserialize)]
struct Test {
    an: String,
}

async fn testen(State(a): State<App>, Json(t): Json<Test>) -> Antwort {
    let z = mail::laden(&db::sperre(&a.db));
    let text = "Diese Testmail kommt vom Nivo-City-Koordinator. Der E-Mail-Versand funktioniert.\n";
    match mail::senden(&z, t.an.trim(), "Nivo City: Testmail", text).await {
        Ok(()) => antwort(StatusCode::OK, "Testmail verschickt"),
        Err(e) => antwort(StatusCode::BAD_GATEWAY, &e),
    }
}

async fn konto(State(a): State<App>, Path(id): Path<i64>) -> Antwort {
    let (k, z) = {
        let c = db::sperre(&a.db);
        (db::holen(&c, id).ok().flatten(), mail::laden(&c))
    };
    let Some(k) = k else { return antwort(StatusCode::NOT_FOUND, "Konto unbekannt") };
    if !z.eingerichtet() {
        return antwort(StatusCode::CONFLICT, "E-Mail ist nicht eingerichtet");
    }
    if k.email.is_empty() {
        return antwort(StatusCode::CONFLICT, "Konto hat keine E-Mail-Adresse");
    }
    match crate::ruecksetzen::vergessen(&a, &k.name, jetzt()) {
        Some((k, code)) => {
            crate::api::mail_im_hintergrund(a.clone(), z, k, code);
            antwort(StatusCode::OK, "Mail mit Code ist unterwegs")
        }
        None => antwort(StatusCode::TOO_MANY_REQUESTS, "Gerade erst verschickt, bitte eine Minute warten"),
    }
}
