//! Vermittlung für Server ohne Portfreigabe (`nivo-city/docs/server/RELAY.md`).
//!
//! Ein Server (Verwaltungsdienst oder Listen-Server im Spiel) hat ein iroh-Schlüsselpaar;
//! der öffentliche Schlüssel ist seine **Server-ID**. Er holt sich eine Herausforderung,
//! signiert sie und meldet damit Adressen, Relay und Kurzangaben. Der Koordinator vergibt
//! dafür einen **Einladungscode** (`NIVO-XXXX-XXXX`) und löst Code oder ID für Spieler auf.
//! Gespielt wird danach direkt (oder übers Relay); der Koordinator sieht keinen Spielverkehr.
use crate::{Ablehnung, Eintrag};
use ed25519_dalek::{Signature, VerifyingKey};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

/// Ohne Erneuerung gilt ein Server nach dieser Zeit als offline (RELAY.md §4a: 2 min).
pub const ONLINE: i64 = 120;
/// So lange ist eine Herausforderung gültig.
pub const HERAUSFORDERUNG_GILT: i64 = 60;
/// Auflösungen je IP und Minute bzw. Tag (RELAY.md §3).
pub const AUFLOESEN_MINUTE: u32 = 30;
pub const AUFLOESEN_TAG: u32 = 300;
/// Anmeldungen (inkl. Herausforderungen) je IP und Minute.
pub const ANMELDEN_MINUTE: u32 = 20;
/// Höchstzahl offener Herausforderungen (Schutz des Speichers).
const MAX_HERAUSFORDERUNGEN: usize = 20_000;
/// Höchstzahl gleichzeitig angemeldeter Server.
const MAX_ONLINE: usize = 20_000;
/// Zeichen der Codes: ohne 0/O/1/I/L.
pub const ALPHABET: &[u8] = b"23456789ABCDEFGHJKMNPQRSTUVWXYZ";

/// Zustand eines angemeldeten Servers (nur im Speicher).
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Anmeldung {
    pub id: String,
    pub code: String,
    pub name: String,
    pub version: String,
    pub relay: String,
    pub adressen: Vec<String>,
    pub passwort: bool,
    pub oeffentlich: bool,
    pub spieler: i64,
    pub max: i64,
    pub beschreibung: String,
    pub karte: String,
    pub gesehen: i64,
    /// Verbindungen gerade direkt bzw. über das Relay (vom Server gemeldet).
    pub direkt: i64,
    pub ueber_relay: i64,
    /// Bytes über das Relay seit Start des Servers (vom Server gemeldet).
    pub relay_bytes: i64,
}

#[derive(Default)]
pub struct Vermittlung {
    herausforderungen: HashMap<String, i64>,
    online: HashMap<String, Anmeldung>,
    /// Code → ID und ID → Code (dauerhaft in `db`, hier gespiegelt).
    codes: HashMap<String, String>,
    ids: HashMap<String, String>,
    /// Schlüssel → (Zeitraum, Anzahl).
    bremse: HashMap<String, (i64, u32)>,
}

/// Volle ID in Normalform: Base32 (RFC 4648, klein, ohne Auffüllung), 52 Zeichen.
/// Nimmt auch die Hex-Form (64 Zeichen) an, wie iroh sie anzeigt.
pub fn id_normal(t: &str) -> Option<String> {
    roh(t).map(|b| data_encoding::BASE32_NOPAD.encode(&b).to_ascii_lowercase())
}

/// Die 32 Bytes des öffentlichen Schlüssels.
pub fn roh(t: &str) -> Option<[u8; 32]> {
    let t = t.trim();
    let v = if t.len() == 64 {
        hex::decode(t).ok()?
    } else {
        data_encoding::BASE32_NOPAD.decode(t.to_ascii_uppercase().as_bytes()).ok()?
    };
    v.try_into().ok()
}

/// Code in Normalform `NIVO-XXXX-XXXX`, sofern die Eingabe einer ist.
pub fn code_normal(t: &str) -> Option<String> {
    let t = t.trim().to_ascii_uppercase();
    let t = t.strip_prefix("NIVO://JOIN/").unwrap_or(&t);
    let t: String = t.strip_prefix("NIVO").unwrap_or(t).chars().filter(|c| *c != '-' && *c != ' ').collect();
    (t.len() == 8 && t.bytes().all(|b| ALPHABET.contains(&b))).then(|| format!("NIVO-{}-{}", &t[..4], &t[4..]))
}

pub fn neuer_code() -> String {
    use rand::Rng;
    let mut r = rand::thread_rng();
    let z: String = (0..8).map(|_| ALPHABET[r.gen_range(0..ALPHABET.len())] as char).collect();
    format!("NIVO-{}-{}", &z[..4], &z[4..])
}

/// Text, den der Server für `zweck` (anmelden, abmelden, code_neu) signiert.
pub fn signiertext(zweck: &str, nonce: &str, id: &str) -> String {
    format!("nivo-server:{zweck}:{nonce}:{id}")
}

fn text(v: &Value, k: &str, max: usize) -> String {
    v[k].as_str().unwrap_or("").chars().filter(|c| !c.is_control()).take(max).collect::<String>().trim().to_string()
}

impl Vermittlung {
    /// Gespeicherte Codes übernehmen (beim Start aus der Datenbank).
    pub fn laden(&mut self, paare: Vec<(String, String)>) {
        for (id, code) in paare {
            self.codes.insert(code.clone(), id.clone());
            self.ids.insert(id, code);
        }
    }

    /// Zählt einen Zugriff; false, wenn `grenze` je `fenster` Sekunden überschritten ist.
    pub fn darf(&mut self, schluessel: &str, grenze: u32, fenster: i64, t: i64) -> bool {
        let k = format!("{fenster}:{schluessel}");
        let b = self.bremse.entry(k).or_insert((t / fenster, 0));
        if b.0 != t / fenster {
            *b = (t / fenster, 0);
        }
        b.1 += 1;
        b.1 <= grenze
    }

    pub fn aufraeumen(&mut self, t: i64) {
        self.herausforderungen.retain(|_, bis| *bis > t);
        self.online.retain(|_, a| t - a.gesehen < ONLINE);
        self.bremse.retain(|k, (z, _)| {
            let f: i64 = k.split(':').next().and_then(|f| f.parse().ok()).unwrap_or(60);
            *z >= t / f - 1
        });
    }

    pub fn herausforderung(&mut self, t: i64) -> Result<String, Ablehnung> {
        self.aufraeumen(t);
        if self.herausforderungen.len() >= MAX_HERAUSFORDERUNGEN {
            return Err(Ablehnung(503, "zu viele offene Herausforderungen"));
        }
        let mut b = [0u8; 24];
        rand::RngCore::fill_bytes(&mut rand::thread_rng(), &mut b);
        let n = hex::encode(b);
        self.herausforderungen.insert(n.clone(), t + HERAUSFORDERUNG_GILT);
        Ok(n)
    }

    /// Prüft die Signatur über eine noch offene Herausforderung (wird dabei verbraucht).
    /// Liefert die ID in Normalform.
    pub fn pruefen(&mut self, v: &Value, zweck: &str, t: i64) -> Result<String, Ablehnung> {
        let id_text = text(v, "id", 80);
        let Some(bytes) = roh(&id_text) else { return Err(Ablehnung(400, "id ungültig")) };
        let id = id_normal(&id_text).unwrap_or_default();
        let nonce = text(v, "nonce", 80);
        match self.herausforderungen.remove(&nonce) {
            Some(bis) if bis > t => {}
            _ => return Err(Ablehnung(401, "Herausforderung unbekannt oder abgelaufen")),
        }
        let sig = hex::decode(text(v, "signatur", 200)).ok().and_then(|s| Signature::from_slice(&s).ok());
        let key = VerifyingKey::from_bytes(&bytes).ok();
        match (key, sig) {
            (Some(k), Some(s)) if k.verify_strict(signiertext(zweck, &nonce, &id).as_bytes(), &s).is_ok() => Ok(id),
            _ => Err(Ablehnung(401, "Signatur falsch")),
        }
    }

    /// Code der ID; vergibt einen neuen, wenn es keinen gibt oder `neu` gesetzt ist.
    /// Rückgabe: (Code, true wenn neu vergeben → in `db` speichern).
    pub fn code_fuer(&mut self, id: &str, neu: bool) -> (String, bool) {
        if !neu {
            if let Some(c) = self.ids.get(id) {
                return (c.clone(), false);
            }
        }
        let code = loop {
            let c = neuer_code();
            if !self.codes.contains_key(&c) {
                break c;
            }
        };
        if let Some(alt) = self.ids.insert(id.to_string(), code.clone()) {
            self.codes.remove(&alt);
        }
        self.codes.insert(code.clone(), id.to_string());
        if let Some(a) = self.online.get_mut(id) {
            a.code = code.clone();
        }
        (code, true)
    }

    /// Anmeldung oder Erneuerung einer bereits geprüften ID.
    pub fn anmelden(
        &mut self,
        id: &str,
        v: &Value,
        gesperrt: &HashSet<String>,
        t: i64,
    ) -> Result<Anmeldung, Ablehnung> {
        if gesperrt.contains(id) {
            return Err(Ablehnung(403, "Server gesperrt"));
        }
        if self.online.len() >= MAX_ONLINE && !self.online.contains_key(id) {
            return Err(Ablehnung(503, "zu viele Server"));
        }
        let zahl = |k: &str| v[k].as_i64().unwrap_or(0).clamp(0, 1 << 50);
        let adressen: Vec<String> = v["adressen"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|a| a.as_str())
            .filter(|a| a.parse::<std::net::SocketAddr>().is_ok())
            .take(16)
            .map(String::from)
            .collect();
        let relay = text(v, "relay", 200);
        let relay = if relay.starts_with("https://") || relay.starts_with("http://") { relay } else { String::new() };
        let (code, _) = self.code_fuer(id, false);
        let a = Anmeldung {
            id: id.to_string(),
            code,
            name: text(v, "name", 40),
            version: text(v, "version", 20),
            relay,
            adressen,
            passwort: v["passwort"].as_bool().unwrap_or(false),
            oeffentlich: v["oeffentlich"].as_bool().unwrap_or(false),
            spieler: zahl("spieler").min(1000),
            max: zahl("max").min(1000),
            beschreibung: text(v, "beschreibung", 200),
            karte: text(v, "karte", 40),
            gesehen: t,
            direkt: zahl("direkt").min(10_000),
            ueber_relay: zahl("ueber_relay").min(10_000),
            relay_bytes: zahl("relay_bytes"),
        };
        self.online.insert(id.to_string(), a.clone());
        Ok(a)
    }

    pub fn abmelden(&mut self, id: &str) {
        self.online.remove(id);
    }

    pub fn sperren(&mut self, id: &str) {
        self.online.remove(id);
    }

    /// Code, Link oder volle ID → Angaben für das Spiel. `standard_relay`, wenn der
    /// Server keines gemeldet hat.
    pub fn aufloesen(&mut self, eingabe: &str, gesperrt: &HashSet<String>, relay: &str, t: i64) -> Option<Value> {
        self.aufraeumen(t);
        let eingabe = eingabe.trim();
        let eingabe = eingabe.strip_prefix("nivo://join/").unwrap_or(eingabe);
        let id = match code_normal(eingabe) {
            Some(c) => self.codes.get(&c).cloned()?,
            None => id_normal(eingabe)?,
        };
        if gesperrt.contains(&id) {
            return None;
        }
        let code = self.ids.get(&id).cloned().unwrap_or_default();
        Some(match self.online.get(&id) {
            Some(a) => json!({
                "id": id, "code": code, "online": true,
                "relay": if a.relay.is_empty() { relay } else { &a.relay },
                "adressen": a.adressen, "name": a.name, "version": a.version,
                "passwort": a.passwort, "spieler": a.spieler, "max": a.max,
            }),
            // Unbekannte, aber gültige ID: offline melden. Das Spiel kann es trotzdem
            // übers Standard-Relay versuchen (z. B. Heimnetz ohne Koordinator).
            None => {
                json!({"id": id, "code": code, "online": false, "relay": relay, "adressen": [], "name": "", "version": "", "passwort": false})
            }
        })
    }

    /// Alle angemeldeten Server (für das Dashboard).
    pub fn alle(&mut self, t: i64) -> Vec<Anmeldung> {
        self.aufraeumen(t);
        let mut v: Vec<Anmeldung> = self.online.values().cloned().collect();
        v.sort_by(|a, b| b.spieler.cmp(&a.spieler).then(a.name.cmp(&b.name)));
        v
    }

    /// Code einer ID (auch offline), für das Dashboard.
    pub fn code(&self, id: &str) -> Option<String> {
        self.ids.get(id).cloned()
    }

    /// Öffentliche Server als Listeneinträge mit Adresse `nivo://join/<id>`.
    pub fn oeffentliche(&mut self, t: i64) -> Vec<Eintrag> {
        self.alle(t)
            .into_iter()
            .filter(|a| a.oeffentlich && !a.name.is_empty())
            .map(|a| Eintrag {
                name: a.name,
                beschreibung: a.beschreibung,
                adresse: format!("nivo://join/{}", a.id),
                spieler: a.spieler,
                max: a.max,
                karte: a.karte,
                passwort: a.passwort,
                version: a.version,
                regeln: Vec::new(),
                gesehen: a.gesehen,
            })
            .collect()
    }
}

#[cfg(test)]
#[path = "vermittlung_tests.rs"]
mod tests;
