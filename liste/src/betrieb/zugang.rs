//! Betreiberzugang zum Web-Dashboard: ein erzeugtes Passwort (Argon2id) und TOTP als Pflicht.
//! Beides liegt in der (mit `NPL_DB_SCHLUESSEL` verschlüsselten) Datenbank unter `geheimnisse`.
use crate::db;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::{Algorithm as Art, Argon2, Params, Version};
use rand::Rng;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use totp_rs::{Algorithm, Secret, TOTP};

const NAME: &str = "betreiber";
pub const AUSSTELLER: &str = "Nivo City Koordinator";
/// Länge des erzeugten Passworts (Zeichen aus [`ZEICHEN`], gut 140 Bit).
const LAENGE: usize = 24;
const ZEICHEN: &[u8] = b"abcdefghijkmnopqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Betreiber {
    pub hash: String,
    /// TOTP-Geheimnis (Base32).
    pub totp: String,
    /// Steigt bei jeder Neueinrichtung; ältere Sitzungen verfallen dann.
    pub version: i64,
    /// Zuletzt angenommener TOTP-Zeitschritt; ein Code gilt nur einmal.
    #[serde(default)]
    pub schritt: i64,
}

/// Argon2id mit 64 MiB, 3 Durchgängen (strenger als die Spielerkonten).
fn argon() -> Argon2<'static> {
    Argon2::new(Art::Argon2id, Version::V0x13, Params::new(65536, 3, 1, None).expect("Argon2-Parameter"))
}

pub fn hashen(p: &str) -> String {
    let salz = SaltString::generate(&mut rand::rngs::OsRng);
    argon().hash_password(p.as_bytes(), &salz).expect("Argon2").to_string()
}

pub fn passt(p: &str, hash: &str) -> bool {
    PasswordHash::new(hash).is_ok_and(|h| argon().verify_password(p.as_bytes(), &h).is_ok())
}

pub fn laden(c: &Connection) -> Option<Betreiber> {
    db::geheimnis(c, NAME).and_then(|b| serde_json::from_slice(&b).ok())
}

pub fn speichern(c: &Connection, b: &Betreiber) -> rusqlite::Result<()> {
    db::geheimnis_setzen(c, NAME, &serde_json::to_vec(b).expect("Betreiber"))
}

/// Web-Zugang abschalten.
pub fn entfernen(c: &Connection) -> rusqlite::Result<()> {
    c.execute("DELETE FROM geheimnisse WHERE name = ?1", [NAME]).map(|_| ())
}

/// Neuer Zugang mit erzeugtem Passwort und TOTP-Geheimnis; liefert auch das Passwort im Klartext.
pub fn neu(alt: Option<&Betreiber>) -> (Betreiber, String) {
    let mut r = rand::rngs::OsRng;
    let passwort: String = (0..LAENGE).map(|_| ZEICHEN[r.gen_range(0..ZEICHEN.len())] as char).collect();
    let geheimnis = Secret::generate_secret().to_encoded().to_string();
    let b =
        Betreiber { hash: hashen(&passwort), totp: geheimnis, version: alt.map_or(1, |a| a.version + 1), schritt: 0 };
    (b, passwort)
}

fn totp(b: &Betreiber) -> Option<TOTP> {
    let roh = Secret::Encoded(b.totp.clone()).to_bytes().ok()?;
    TOTP::new(Algorithm::SHA1, 6, 1, 30, roh, Some(AUSSTELLER.into()), "betreiber".into()).ok()
}

/// `otpauth://`-Adresse für die Authenticator-App.
pub fn otpauth(b: &Betreiber) -> String {
    totp(b).map(|t| t.get_url()).unwrap_or_default()
}

/// Zeitschritt des Codes (± 30 s), wenn er passt und jünger ist als der zuletzt benutzte.
pub fn schritt(b: &Betreiber, code: &str, jetzt: i64) -> Option<i64> {
    let code = code.trim();
    if code.len() != 6 || !code.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let t = totp(b)?;
    let jetzt = jetzt.max(0) / 30;
    (jetzt - 1..=jetzt + 1).filter(|s| *s > b.schritt).find(|s| super::gleich(&t.generate(*s as u64 * 30), code))
}

/// Prüft einen Code und verbraucht ihn (Schritt wird gespeichert); false bei falsch oder schon benutzt.
pub fn verbrauchen(c: &Connection, code: &str, jetzt: i64) -> bool {
    let Some(mut b) = laden(c) else { return false };
    let Some(s) = schritt(&b, code, jetzt) else { return false };
    b.schritt = s;
    speichern(c, &b).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_gilt_nur_einmal_und_kurz() {
        let (b, passwort) = neu(None);
        assert_eq!(passwort.len(), LAENGE);
        assert!(passt(&passwort, &b.hash) && !passt("falsch", &b.hash));
        let t = totp(&b).unwrap();
        let jetzt = 1_000_000_020;
        let code = t.generate(jetzt as u64);
        let s = schritt(&b, &code, jetzt).expect("gültig");
        assert_eq!(schritt(&b, &code, jetzt + 30), Some(s), "± 30 s");
        assert_eq!(schritt(&b, &code, jetzt + 90), None, "zu alt");
        assert_eq!(schritt(&Betreiber { schritt: s, ..b.clone() }, &code, jetzt), None, "schon benutzt");
        assert_eq!(schritt(&b, "12345", jetzt), None);
        assert!(otpauth(&b).starts_with("otpauth://totp/"));
        assert_eq!(neu(Some(&b)).0.version, 2);
    }

    #[test]
    fn speichern_verbrauchen_entfernen() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE geheimnisse (name TEXT PRIMARY KEY, wert BLOB NOT NULL);").unwrap();
        let (b, _) = neu(None);
        speichern(&c, &b).unwrap();
        let code = totp(&b).unwrap().generate(600);
        assert!(verbrauchen(&c, &code, 600));
        assert!(!verbrauchen(&c, &code, 600), "zweites Mal abgelehnt");
        entfernen(&c).unwrap();
        assert!(laden(&c).is_none());
    }
}
