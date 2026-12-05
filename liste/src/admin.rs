//! Verwaltungs-Schnittstelle für das Terminal-Dashboard. Lauscht nur auf
//! `NPL_ADMIN` (Standard 127.0.0.1:24571, im Container also nur von innen erreichbar).
use crate::zentrale::App;
use crate::{db, jetzt};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

type Antwort = (StatusCode, Json<Value>);

pub fn router(app: App) -> Router {
    Router::new()
        .route("/admin/status", get(status))
        .route("/admin/konten", get(suchen))
        .route("/admin/konten/{id}/sperren", post(sperren))
        .route("/admin/konten/{id}/entsperren", post(entsperren))
        .route("/admin/konten/{id}/loeschen", post(loeschen))
        .route("/admin/sichern", post(sichern))
        .route("/admin/version", post(version_setzen))
        .route("/admin/protokoll", get(protokoll))
        .route("/admin/server/sperren", post(server_sperren))
        .route("/admin/server/entsperren", post(server_entsperren))
        .merge(crate::admin_mail::router())
        .with_state(app)
}

fn ok(v: Value) -> Antwort {
    (StatusCode::OK, Json(v))
}

fn fehler(code: StatusCode, t: &str) -> Antwort {
    (code, Json(json!({"text": t})))
}

async fn status(State(a): State<App>) -> Json<Value> {
    let t = jetzt();
    let server = a.liste.lock().unwrap_or_else(|e| e.into_inner()).alle(t);
    let c = db::sperre(&a.db);
    let z = |sql: &str| db::zahl(&c, sql, t);
    Json(json!({
        "jetzt": t,
        "laeuft_seit": a.start,
        "server": server,
        "spieler_online": server.iter().map(|e| e.spieler).sum::<i64>(),
        "konten": z("SELECT COUNT(*) FROM konten WHERE ?1 = ?1"),
        "neu_24h": z("SELECT COUNT(*) FROM konten WHERE erstellt > ?1 - 86400"),
        "aktiv_24h": z("SELECT COUNT(*) FROM konten WHERE zuletzt > ?1 - 86400"),
        "gesperrt": z("SELECT COUNT(*) FROM konten WHERE gesperrt_bis > ?1"),
        "fehlversuche_24h": z("SELECT COUNT(*) FROM protokoll WHERE art = 'fehlversuch' AND zeit > ?1 - 86400"),
        "verlauf": db::verlauf(&c, t - 86400).unwrap_or_default(),
        "gesperrte_server": db::gesperrte_server(&c).unwrap_or_default(),
        "server_ids": a.vermittlung().alle(t),
        "versionsverlauf": db::versionsverlauf(&c, t - 30 * 86400).unwrap_or_default(),
        "neueste_version": db::einstellung(&c, "neueste_version"),
        "hinweis": db::einstellung(&c, "hinweis"),
    }))
}

#[derive(Deserialize)]
struct Suche {
    #[serde(default)]
    q: String,
}

async fn suchen(State(a): State<App>, Query(s): Query<Suche>) -> Json<Value> {
    Json(json!({"konten": db::suchen(&db::sperre(&a.db), s.q.trim(), 200).unwrap_or_default()}))
}

#[derive(Deserialize)]
struct Sperre {
    /// Dauer in Tagen; 0 oder fehlend = dauerhaft.
    #[serde(default)]
    tage: i64,
    #[serde(default)]
    grund: String,
}

async fn sperren(State(a): State<App>, Path(id): Path<i64>, Json(s): Json<Sperre>) -> Antwort {
    let t = jetzt();
    let bis = if s.tage > 0 { t + s.tage.min(36500) * 86400 } else { db::FUER_IMMER };
    let grund: String = s.grund.chars().filter(|c| !c.is_control()).take(200).collect();
    let c = db::sperre(&a.db);
    match db::sperren(&c, id, bis, &grund) {
        Ok(true) => {
            let dauer = if s.tage > 0 { format!("{} Tage", s.tage) } else { "dauerhaft".into() };
            db::protokollieren(&c, "sperre", &format!("Konto #{id} gesperrt ({dauer}): {grund}"), t);
            ok(json!({"ok": true}))
        }
        Ok(false) => fehler(StatusCode::NOT_FOUND, "Konto nicht gefunden"),
        Err(_) => fehler(StatusCode::INTERNAL_SERVER_ERROR, "Datenbankfehler"),
    }
}

async fn entsperren(State(a): State<App>, Path(id): Path<i64>) -> Antwort {
    let c = db::sperre(&a.db);
    match db::sperren(&c, id, 0, "") {
        Ok(true) => {
            db::protokollieren(&c, "sperre", &format!("Konto #{id} entsperrt"), jetzt());
            ok(json!({"ok": true}))
        }
        Ok(false) => fehler(StatusCode::NOT_FOUND, "Konto nicht gefunden"),
        Err(_) => fehler(StatusCode::INTERNAL_SERVER_ERROR, "Datenbankfehler"),
    }
}

async fn protokoll(State(a): State<App>) -> Json<Value> {
    Json(json!({"zeilen": db::protokoll(&db::sperre(&a.db), 300).unwrap_or_default()}))
}

#[derive(Deserialize)]
struct ServerSperre {
    adresse: String,
    #[serde(default)]
    grund: String,
}

/// Server-IDs in Normalform, Adressen unverändert.
fn ziel(adresse: &str) -> String {
    crate::vermittlung::id_normal(adresse).unwrap_or_else(|| adresse.trim().to_string())
}

async fn server_sperren(State(a): State<App>, Json(mut s): Json<ServerSperre>) -> Antwort {
    let t = jetzt();
    s.adresse = ziel(&s.adresse);
    a.vermittlung().sperren(&s.adresse);
    let c = db::sperre(&a.db);
    if db::server_sperren(&c, &s.adresse, &s.grund, t).is_err() {
        return fehler(StatusCode::INTERNAL_SERVER_ERROR, "Datenbankfehler");
    }
    a.liste.lock().unwrap_or_else(|e| e.into_inner()).sperren(&s.adresse);
    db::protokollieren(&c, "server", &format!("Server {} gesperrt: {}", s.adresse, s.grund), t);
    ok(json!({"ok": true}))
}

async fn server_entsperren(State(a): State<App>, Json(mut s): Json<ServerSperre>) -> Antwort {
    s.adresse = ziel(&s.adresse);
    let c = db::sperre(&a.db);
    let weg = db::server_entsperren(&c, &s.adresse).unwrap_or(false);
    a.liste.lock().unwrap_or_else(|e| e.into_inner()).gesperrt.remove(&s.adresse);
    if weg {
        db::protokollieren(&c, "server", &format!("Server {} entsperrt", s.adresse), jetzt());
    }
    ok(json!({"ok": weg}))
}

async fn loeschen(State(a): State<App>, Path(id): Path<i64>) -> Antwort {
    let c = db::sperre(&a.db);
    match db::loeschen(&c, id) {
        Ok(true) => {
            db::protokollieren(&c, "konto", &format!("Konto #{id} vom Betreiber gelöscht"), jetzt());
            ok(json!({"ok": true}))
        }
        Ok(false) => fehler(StatusCode::NOT_FOUND, "Konto nicht gefunden"),
        Err(_) => fehler(StatusCode::INTERNAL_SERVER_ERROR, "Datenbankfehler"),
    }
}

async fn sichern(State(a): State<App>) -> Antwort {
    match crate::datenschutz::sichern(&a, jetzt()) {
        Ok(ordner) => ok(json!({"ok": true, "ordner": ordner})),
        Err(e) => fehler(StatusCode::INTERNAL_SERVER_ERROR, &e),
    }
}

#[derive(Deserialize)]
struct Veroeffentlichung {
    version: String,
    #[serde(default)]
    hinweis: String,
}

/// Neueste Version und Hinweis setzen; geht mit jeder Meldungsantwort an die Server.
async fn version_setzen(State(a): State<App>, Json(v): Json<Veroeffentlichung>) -> Antwort {
    let sauber = |t: &str, max: usize| t.chars().filter(|c| !c.is_control()).take(max).collect::<String>();
    let (version, hinweis) = (sauber(v.version.trim(), 20), sauber(v.hinweis.trim(), 300));
    let c = db::sperre(&a.db);
    let r =
        db::einstellung_setzen(&c, "neueste_version", &version).and(db::einstellung_setzen(&c, "hinweis", &hinweis));
    if r.is_err() {
        return fehler(StatusCode::INTERNAL_SERVER_ERROR, "Datenbankfehler");
    }
    db::protokollieren(&c, "version", &format!("Neueste Version {version}: {hinweis}"), jetzt());
    ok(json!({"ok": true}))
}
