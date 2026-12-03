//! Listendienst: Öffentliche Server melden sich jede Minute, Spiele holen die Liste.
//! Er speichert keine Konten und keine Spielerdaten, nur die Meldungen im Speicher.
#![warn(clippy::too_many_lines)]
use axum::extract::{ConnectInfo, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

/// Ohne neue Meldung verschwindet ein Eintrag nach dieser Zeit.
pub const ABLAUF: i64 = 180;
/// So viele Meldungen je Adresse und Minute.
const MELDUNGEN_JE_MINUTE: u32 = 6;
pub const MAX_EINTRAEGE: usize = 2000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Eintrag {
    pub name: String,
    pub beschreibung: String,
    pub adresse: String,
    pub spieler: i64,
    pub max: i64,
    pub karte: String,
    pub passwort: bool,
    pub version: String,
    #[serde(default)]
    pub gesehen: i64,
}

#[derive(Default)]
pub struct Liste {
    /// Adresse des Spielservers → Eintrag.
    eintraege: HashMap<String, Eintrag>,
    /// Absender → (Minute, Anzahl).
    bremse: HashMap<String, (i64, u32)>,
}

pub type Geteilt = Arc<Mutex<Liste>>;

pub fn jetzt() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn text(v: &Value, k: &str, max: usize) -> String {
    v[k].as_str().unwrap_or("").chars().filter(|c| !c.is_control()).take(max).collect::<String>().trim().to_string()
}

/// Meldung prüfen und säubern.
pub fn pruefen(v: &Value) -> Result<Eintrag, &'static str> {
    let adresse = text(v, "adresse", 200);
    let gut = ["ws://", "wss://"].iter().any(|p| adresse.starts_with(p)) && !adresse.contains(char::is_whitespace);
    if !gut {
        return Err("adresse muss mit ws:// oder wss:// beginnen");
    }
    let name = text(v, "name", 40);
    if name.is_empty() {
        return Err("name fehlt");
    }
    let zahl = |k: &str| v[k].as_i64().unwrap_or(0).clamp(0, 1000);
    Ok(Eintrag {
        name,
        beschreibung: text(v, "beschreibung", 200),
        adresse,
        spieler: zahl("spieler"),
        max: zahl("max"),
        karte: text(v, "karte", 40),
        passwort: v["passwort"].as_bool().unwrap_or(false),
        version: text(v, "version", 20),
        gesehen: 0,
    })
}

impl Liste {
    pub fn melden(&mut self, absender: &str, mut e: Eintrag, t: i64) -> Result<(), &'static str> {
        let b = self.bremse.entry(absender.to_string()).or_insert((t / 60, 0));
        if b.0 != t / 60 {
            *b = (t / 60, 0);
        }
        b.1 += 1;
        if b.1 > MELDUNGEN_JE_MINUTE {
            return Err("zu viele Meldungen");
        }
        self.aufraeumen(t);
        if self.eintraege.len() >= MAX_EINTRAEGE && !self.eintraege.contains_key(&e.adresse) {
            return Err("Liste voll");
        }
        e.gesehen = t;
        self.eintraege.insert(e.adresse.clone(), e);
        Ok(())
    }

    pub fn aufraeumen(&mut self, t: i64) {
        self.eintraege.retain(|_, e| t - e.gesehen < ABLAUF);
        self.bremse.retain(|_, (m, _)| *m >= t / 60 - 1);
    }

    pub fn alle(&mut self, t: i64) -> Vec<Eintrag> {
        self.aufraeumen(t);
        let mut v: Vec<Eintrag> = self.eintraege.values().cloned().collect();
        v.sort_by(|a, b| b.spieler.cmp(&a.spieler).then(a.name.cmp(&b.name)));
        v
    }
}

pub fn router(liste: Geteilt) -> Router {
    Router::new()
        .route("/server", get(server))
        .route("/melden", post(melden))
        .layer(axum::extract::DefaultBodyLimit::max(4096))
        .with_state(liste)
}

async fn server(State(l): State<Geteilt>) -> Json<Value> {
    let alle = l.lock().unwrap_or_else(|e| e.into_inner()).alle(jetzt());
    Json(json!({"server": alle}))
}

async fn melden(
    State(l): State<Geteilt>,
    ConnectInfo(von): ConnectInfo<SocketAddr>,
    Json(v): Json<Value>,
) -> (StatusCode, Json<Value>) {
    let ergebnis =
        pruefen(&v).and_then(|e| l.lock().unwrap_or_else(|x| x.into_inner()).melden(&von.ip().to_string(), e, jetzt()));
    match ergebnis {
        Ok(()) => (StatusCode::OK, Json(json!({"ok": true}))),
        Err(t) => (StatusCode::BAD_REQUEST, Json(json!({"text": t}))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meldung(adresse: &str) -> Value {
        json!({"name": "Nacht\u{7}stadt", "adresse": adresse, "spieler": 3, "max": 16, "karte": "neontal", "passwort": true})
    }

    #[test]
    fn melden_ablauf_und_bremse() {
        let mut l = Liste::default();
        l.melden("1.2.3.4", pruefen(&meldung("wss://a.example.org")).unwrap(), 1000).unwrap();
        let alle = l.alle(1000);
        assert_eq!(alle[0].name, "Nachtstadt");
        assert!(l.alle(1000 + ABLAUF).is_empty(), "ohne Meldung weg");
        for i in 0..6 {
            l.melden("9.9.9.9", pruefen(&meldung(&format!("ws://h{i}:1"))).unwrap(), 2000).unwrap();
        }
        assert!(l.melden("9.9.9.9", pruefen(&meldung("ws://x:1")).unwrap(), 2000).is_err());
        assert!(l.melden("9.9.9.9", pruefen(&meldung("ws://x:1")).unwrap(), 2060).is_ok());
    }

    #[test]
    fn schlechte_meldungen() {
        assert!(pruefen(&meldung("http://x")).is_err());
        assert!(pruefen(&meldung("ws://a b")).is_err());
        assert!(pruefen(&json!({"adresse": "ws://x"})).is_err());
    }
}
