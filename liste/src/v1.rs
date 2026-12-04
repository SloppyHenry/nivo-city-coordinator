//! Schnittstelle der Vermittlung (`vermittlung.rs`, RELAY.md §5).
//!
//! | Weg | Zweck |
//! |---|---|
//! | `POST /v1/server/herausforderung` | → `{nonce, gilt}`; der Server signiert damit seine nächste Meldung |
//! | `POST /v1/server/anmelden` | `{id, nonce, signatur, relay, adressen, name, version, passwort, oeffentlich, spieler, max, direkt, ueber_relay, relay_bytes}` → `{code, ...}`; alle 60 s erneuern |
//! | `POST /v1/server/abmelden` | `{id, nonce, signatur}` → sofort offline |
//! | `POST /v1/server/code_neu` | `{id, nonce, signatur}` → `{code}`; der alte Code wird ungültig |
//! | `GET /v1/aufloesen/{code-oder-id}` | → `{id, code, online, relay, adressen, name, version, passwort}` (30/min, 300/Tag je IP) |
//! | `POST /v1/relay/zugang` | für `iroh-relay` (`access.http`): Kopf `X-Iroh-Endpoint-Id` → `true`, außer die ID ist gesperrt |
//!
//! Signiert wird `nivo-server:<zweck>:<nonce>:<id>` mit dem iroh-Schlüssel (Ed25519, Hex).
use crate::absender::Absender;
use crate::vermittlung::{self as vm, ANMELDEN_MINUTE, AUFLOESEN_MINUTE, AUFLOESEN_TAG};
use crate::zentrale::App;
use crate::{db, jetzt, Ablehnung};
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Value};

type Antwort = (StatusCode, Json<Value>);

pub fn router(app: App) -> Router {
    Router::new()
        .route("/v1/server/herausforderung", post(herausforderung))
        .route("/v1/server/anmelden", post(anmelden))
        .route("/v1/server/abmelden", post(abmelden))
        .route("/v1/server/code_neu", post(code_neu))
        .route("/v1/aufloesen/{was}", get(aufloesen))
        .route("/v1/relay/zugang", post(relay_zugang))
        .layer(axum::extract::DefaultBodyLimit::max(8192))
        .with_state(app)
}

fn nein(Ablehnung(code, t): Ablehnung) -> Antwort {
    (StatusCode::from_u16(code).unwrap_or(StatusCode::BAD_REQUEST), Json(json!({"text": t})))
}

fn gebremst() -> Antwort {
    nein(Ablehnung(429, "zu viele Anfragen, bitte warten"))
}

async fn herausforderung(State(a): State<App>, Absender(von): Absender) -> Antwort {
    let t = jetzt();
    let mut v = a.vermittlung();
    if !v.darf(&format!("anm:{von}"), ANMELDEN_MINUTE, 60, t) {
        return gebremst();
    }
    match v.herausforderung(t) {
        Ok(n) => (StatusCode::OK, Json(json!({"nonce": n, "gilt": vm::HERAUSFORDERUNG_GILT}))),
        Err(e) => nein(e),
    }
}

/// Bremse je IP, dann Signatur prüfen; liefert die geprüfte ID.
fn signiert(a: &App, von: &str, v: &Value, zweck: &str) -> Result<String, Ablehnung> {
    let t = jetzt();
    let mut vm = a.vermittlung();
    if !vm.darf(&format!("anm:{von}"), ANMELDEN_MINUTE, 60, t) {
        return Err(Ablehnung(429, "zu viele Anfragen, bitte warten"));
    }
    vm.pruefen(v, zweck, t)
}

async fn anmelden(State(a): State<App>, Absender(von): Absender, Json(v): Json<Value>) -> Antwort {
    let id = match signiert(&a, &von, &v, "anmelden") {
        Ok(id) => id,
        Err(e) => return nein(e),
    };
    let (t, gesperrt) = (jetzt(), a.gesperrt());
    let neu = a.vermittlung().code(&id).is_none();
    let r = a.vermittlung().anmelden(&id, &v, &gesperrt, t);
    match r {
        Ok(an) => {
            let c = db::sperre(&a.db);
            if neu {
                let _ = db::code_speichern(&c, &id, &an.code, t);
                db::protokollieren(&c, "server", &format!("Server-ID {} bekam Code {}", kurz(&id), an.code), t);
            }
            db::version_merken(&c, &id, &an.version, t);
            drop(c);
            let mut antwort = json!({"ok": true, "id": id, "code": an.code, "relay": a.relay, "erneuern": 60});
            if let (Some(o), Value::Object(p)) = (antwort.as_object_mut(), crate::api::veroeffentlichung(&a)) {
                o.extend(p);
            }
            (StatusCode::OK, Json(antwort))
        }
        Err(e) => nein(e),
    }
}

/// Erste 8 Zeichen der ID für Protokoll und Anzeige.
pub fn kurz(id: &str) -> &str {
    id.get(..8).unwrap_or(id)
}

async fn abmelden(State(a): State<App>, Absender(von): Absender, Json(v): Json<Value>) -> Antwort {
    match signiert(&a, &von, &v, "abmelden") {
        Ok(id) => {
            a.vermittlung().abmelden(&id);
            (StatusCode::OK, Json(json!({"ok": true})))
        }
        Err(e) => nein(e),
    }
}

async fn code_neu(State(a): State<App>, Absender(von): Absender, Json(v): Json<Value>) -> Antwort {
    let id = match signiert(&a, &von, &v, "code_neu") {
        Ok(id) => id,
        Err(e) => return nein(e),
    };
    if a.gesperrt().contains(&id) {
        return nein(Ablehnung(403, "Server gesperrt"));
    }
    let (code, _) = a.vermittlung().code_fuer(&id, true);
    let (c, t) = (db::sperre(&a.db), jetzt());
    if db::code_speichern(&c, &id, &code, t).is_err() {
        return nein(Ablehnung(500, "Datenbankfehler"));
    }
    db::protokollieren(&c, "server", &format!("Server-ID {} würfelt neuen Code {code}", kurz(&id)), t);
    (StatusCode::OK, Json(json!({"ok": true, "code": code})))
}

async fn aufloesen(State(a): State<App>, Absender(von): Absender, Path(was): Path<String>) -> Antwort {
    let t = jetzt();
    let gesperrt = a.gesperrt();
    let mut v = a.vermittlung();
    if !v.darf(&format!("auf:{von}"), AUFLOESEN_MINUTE, 60, t)
        || !v.darf(&format!("auf:{von}"), AUFLOESEN_TAG, 86400, t)
    {
        return gebremst();
    }
    match v.aufloesen(&was, &gesperrt, &a.relay, t) {
        Some(r) => (StatusCode::OK, Json(r)),
        None => nein(Ablehnung(404, "Server unbekannt")),
    }
}

/// Zugangsprüfung des Relays: Jeder darf, außer gesperrte Server-IDs (RELAY.md §7).
async fn relay_zugang(State(a): State<App>, kopf: HeaderMap) -> &'static str {
    let roh = kopf.get("x-iroh-endpoint-id").and_then(|h| h.to_str().ok()).unwrap_or("");
    match vm::id_normal(roh) {
        Some(id) if !a.gesperrt().contains(&id) => "true",
        _ => "false",
    }
}
