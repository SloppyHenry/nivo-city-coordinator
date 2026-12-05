//! Listendienst: Öffentliche Server melden sich jede Minute, Spiele holen die Liste.
//! Die Meldungen liegen nur im Speicher; Konten, Sperren und Verlauf in SQLite (`db`).
#![warn(clippy::too_many_lines)]
pub mod absender;
pub mod admin;
pub mod admin_mail;
pub mod api;
pub mod betrieb;
pub mod datenschutz;
pub mod db;
pub mod konten;
pub mod mail;
pub mod pruefung;
pub mod ruecksetzen;
pub mod token;
pub mod v1;
pub mod vermittlung;
pub mod verschluesselung;
pub mod zentrale;

use axum::extract::{ConnectInfo, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

/// Ohne neue Meldung verschwindet ein Eintrag nach dieser Zeit.
pub const ABLAUF: i64 = 180;
/// So viele Meldungen je Absender-IP und Minute.
const MELDUNGEN_JE_MINUTE: u32 = 6;
/// So viele Meldungen je gemeldeter Server-Adresse und Minute.
const JE_ADRESSE_MINUTE: u32 = 3;
/// Das Server-Token gilt nach der letzten Meldung noch so lange.
pub const TOKEN_GILT: i64 = ABLAUF + 24 * 3600;
/// Kopf `Cache-Control` der Liste (Lesepfad cachebar).
pub const CACHE: &str = "public, max-age=10";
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
    /// Kurzangaben zu den Serverregeln (`SERVERREGELN.md`), z. B. „pvp_aus“.
    #[serde(default)]
    pub regeln: Vec<String>,
    #[serde(default)]
    pub gesehen: i64,
}

#[derive(Default)]
pub struct Liste {
    /// Adresse des Spielservers → Eintrag.
    eintraege: HashMap<String, Eintrag>,
    /// Absender bzw. `@adresse` → (Minute, Anzahl).
    bremse: HashMap<String, (i64, u32)>,
    /// Adresse → (SHA-256 des Server-Tokens, gültig bis).
    tokens: HashMap<String, (String, i64)>,
    /// Vom Betreiber gesperrte Server-Adressen (dauerhaft in `db`).
    pub gesperrt: HashSet<String>,
    /// Nur Einträge zeigen, deren Adresse der Koordinator selbst erreicht hat (`pruefung`).
    pub pruefen: bool,
    /// Adresse → zuletzt erfolgreich geprüft.
    bestaetigt: HashMap<String, i64>,
    /// Adresse → letzter Fehlschlag (für Pause und Protokoll).
    fehler: HashMap<String, i64>,
}

/// Abgelehnte Meldung: HTTP-Status und Text.
#[derive(Debug, PartialEq)]
pub struct Ablehnung(pub u16, pub &'static str);

fn sha256_hex(t: &str) -> String {
    use sha2::Digest;
    hex::encode(sha2::Sha256::digest(t.as_bytes()))
}

fn neues_token() -> String {
    use rand::RngCore;
    let mut b = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut b);
    hex::encode(b)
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
        regeln: regeln(v),
        gesehen: 0,
    })
}

fn regeln(v: &Value) -> Vec<String> {
    let liste = v["regeln"].as_array().cloned().unwrap_or_default();
    liste
        .iter()
        .filter_map(|r| r.as_str())
        .take(10)
        .map(|r| r.chars().filter(|c| c.is_alphanumeric() || *c == '_').take(30).collect())
        .collect()
}

impl Liste {
    fn zaehlen(&mut self, schluessel: &str, grenze: u32, t: i64) -> bool {
        let b = self.bremse.entry(schluessel.to_string()).or_insert((t / 60, 0));
        if b.0 != t / 60 {
            *b = (t / 60, 0);
        }
        b.1 += 1;
        b.1 <= grenze
    }

    /// Meldung annehmen. Die erste Meldung einer Adresse bekommt ein neues Server-Token
    /// (Rückgabe), jede weitere muss es mitschicken.
    pub fn melden(&mut self, absender: &str, mut e: Eintrag, token: &str, t: i64) -> Result<Option<String>, Ablehnung> {
        if !self.zaehlen(absender, MELDUNGEN_JE_MINUTE, t)
            || !self.zaehlen(&format!("@{}", e.adresse), JE_ADRESSE_MINUTE, t)
        {
            return Err(Ablehnung(429, "zu viele Meldungen"));
        }
        if self.gesperrt.contains(&e.adresse) {
            return Err(Ablehnung(403, "Server gesperrt"));
        }
        self.aufraeumen(t);
        let neu = match self.tokens.get(&e.adresse) {
            Some((hash, _)) if *hash != sha256_hex(token) => return Err(Ablehnung(403, "Server-Token falsch")),
            Some(_) => None,
            None => Some(neues_token()),
        };
        if self.eintraege.len() >= MAX_EINTRAEGE && !self.eintraege.contains_key(&e.adresse) {
            return Err(Ablehnung(503, "Liste voll"));
        }
        let hash = neu.as_deref().map_or_else(|| sha256_hex(token), sha256_hex);
        self.tokens.insert(e.adresse.clone(), (hash, t + TOKEN_GILT));
        e.gesehen = t;
        self.eintraege.insert(e.adresse.clone(), e);
        Ok(neu)
    }

    /// Sperrt eine Adresse und nimmt sie sofort aus der Liste.
    pub fn sperren(&mut self, adresse: &str) {
        self.gesperrt.insert(adresse.to_string());
        self.eintraege.remove(adresse);
        self.tokens.remove(adresse);
    }

    /// Gemeldete Adressen, die geprüft werden sollten (neu, abgelaufen; nach Fehler 1 Minute Pause).
    pub fn zu_pruefen(&mut self, t: i64) -> Vec<String> {
        if !self.pruefen {
            return Vec::new();
        }
        self.aufraeumen(t);
        let mut v: Vec<String> = self
            .eintraege
            .keys()
            .filter(|a| self.bestaetigt.get(*a).is_none_or(|z| t - z >= pruefung::GUELTIG))
            .filter(|a| self.fehler.get(*a).is_none_or(|z| t - z >= 60))
            .cloned()
            .collect();
        v.sort();
        v
    }

    pub fn geprueft(&mut self, adresse: &str, t: i64) {
        self.bestaetigt.insert(adresse.to_string(), t);
        self.fehler.remove(adresse);
    }

    /// Fehlschlag merken; true beim ersten Fehlschlag in Folge (dann protokollieren).
    pub fn fehlgeschlagen(&mut self, adresse: &str, t: i64) -> bool {
        self.bestaetigt.remove(adresse);
        self.fehler.insert(adresse.to_string(), t).is_none()
    }

    fn sichtbar(&self, e: &Eintrag, t: i64) -> bool {
        !self.pruefen || self.bestaetigt.get(&e.adresse).is_some_and(|z| t - z < pruefung::GUELTIG + 120)
    }

    pub fn aufraeumen(&mut self, t: i64) {
        self.eintraege.retain(|_, e| t - e.gesehen < ABLAUF);
        self.bremse.retain(|_, (m, _)| *m >= t / 60 - 1);
        self.tokens.retain(|_, (_, bis)| *bis > t);
        let e = &self.eintraege;
        self.bestaetigt.retain(|a, _| e.contains_key(a));
        self.fehler.retain(|a, _| e.contains_key(a));
    }

    pub fn alle(&mut self, t: i64) -> Vec<Eintrag> {
        self.aufraeumen(t);
        let mut v: Vec<Eintrag> = self.eintraege.values().filter(|e| self.sichtbar(e, t)).cloned().collect();
        v.sort_by(|a, b| b.spieler.cmp(&a.spieler).then(a.name.cmp(&b.name)));
        v
    }
}

pub fn router(liste: Geteilt) -> Router {
    Router::new()
        .route("/server", get(server))
        .route("/melden", post(melden))
        .route("/health", get(|| async { "ok" }))
        .layer(axum::extract::DefaultBodyLimit::max(4096))
        .with_state(liste)
}

pub async fn server(State(l): State<Geteilt>) -> impl axum::response::IntoResponse {
    let alle = l.lock().unwrap_or_else(|e| e.into_inner()).alle(jetzt());
    ([(axum::http::header::CACHE_CONTROL, CACHE)], Json(json!({"server": alle})))
}

async fn melden(
    State(l): State<Geteilt>,
    ConnectInfo(von): ConnectInfo<SocketAddr>,
    Json(v): Json<Value>,
) -> (StatusCode, Json<Value>) {
    match melden_mit(&l, &von.ip().to_string(), &v).map(|(neu, _)| neu) {
        Ok(neu) => (StatusCode::OK, Json(json!({"ok": true, "token": neu}))),
        Err(Ablehnung(code, t)) => {
            (StatusCode::from_u16(code).unwrap_or(StatusCode::BAD_REQUEST), Json(json!({"text": t})))
        }
    }
}

/// Meldung prüfen und annehmen; liefert das neue Server-Token und den Eintrag.
pub fn melden_mit(l: &Geteilt, ip: &str, v: &Value) -> Result<(Option<String>, Eintrag), Ablehnung> {
    let token = v["token"].as_str().unwrap_or("");
    let e = pruefen(v).map_err(|t| Ablehnung(400, t))?;
    let neu = l.lock().unwrap_or_else(|x| x.into_inner()).melden(ip, e.clone(), token, jetzt())?;
    Ok((neu, e))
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
        l.melden("1.2.3.4", pruefen(&meldung("wss://a.example.org")).unwrap(), "", 1000).unwrap();
        let alle = l.alle(1000);
        assert_eq!(alle[0].name, "Nachtstadt");
        assert!(l.alle(1000 + ABLAUF).is_empty(), "ohne Meldung weg");
        for i in 0..6 {
            l.melden("9.9.9.9", pruefen(&meldung(&format!("ws://h{i}:1"))).unwrap(), "", 2000).unwrap();
        }
        assert_eq!(l.melden("9.9.9.9", pruefen(&meldung("ws://x:1")).unwrap(), "", 2000).unwrap_err().0, 429);
        assert!(l.melden("9.9.9.9", pruefen(&meldung("ws://x:1")).unwrap(), "", 2060).is_ok());
    }

    #[test]
    fn token_schuetzt_die_adresse() {
        let mut l = Liste::default();
        let e = || pruefen(&meldung("wss://b.example.org")).unwrap();
        let token = l.melden("1.1.1.1", e(), "", 0).unwrap().expect("erstes Token");
        assert_eq!(l.melden("6.6.6.6", e(), "falsch", 61).unwrap_err(), Ablehnung(403, "Server-Token falsch"));
        assert_eq!(l.melden("1.1.1.1", e(), &token, 122), Ok(None));
        assert!(l.melden("6.6.6.6", e(), "", 122 + TOKEN_GILT).unwrap().is_some(), "verfallen: neu vergeben");
    }

    #[test]
    fn nur_gepruefte_sichtbar() {
        let mut l = Liste { pruefen: true, ..Liste::default() };
        l.melden("1.1.1.1", pruefen(&meldung("wss://c.example.org")).unwrap(), "", 0).unwrap();
        assert!(l.alle(0).is_empty(), "ungeprüft unsichtbar");
        assert_eq!(l.zu_pruefen(0), vec!["wss://c.example.org".to_string()]);
        assert!(l.fehlgeschlagen("wss://c.example.org", 0));
        assert!(l.zu_pruefen(30).is_empty(), "Pause nach Fehler");
        l.geprueft("wss://c.example.org", 70);
        assert_eq!(l.alle(70).len(), 1);
        assert!(l.zu_pruefen(80).is_empty());
    }

    #[test]
    fn regeln_begrenzt() {
        let v = json!({"regeln": ["pvp_aus", "<b>x</b>", 5]});
        assert_eq!(regeln(&v), vec!["pvp_aus".to_string(), "bxb".to_string()]);
    }

    #[test]
    fn schlechte_meldungen() {
        assert!(pruefen(&meldung("http://x")).is_err());
        assert!(pruefen(&meldung("ws://a b")).is_err());
        assert!(pruefen(&json!({"adresse": "ws://x"})).is_err());
    }
}
