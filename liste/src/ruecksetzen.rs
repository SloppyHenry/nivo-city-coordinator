//! Passwort vergessen (ANMELDUNG.md): Code per E-Mail, einmal gültig, 30 Minuten,
//! höchstens 5 Fehlversuche. Die Antworten verraten nicht, ob es ein Konto gibt.
//! Nach dem Zurücksetzen steigt die Kontoversion: alle Tokens verfallen.
use crate::db::{self, Konto};
use crate::konten::{hashen, passwort_pruefen, Nein};
use crate::zentrale::Zentrale;
use rusqlite::{params, Connection, OptionalExtension};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

pub const GILT: i64 = 30 * 60;
pub const VERSUCHE: i64 = 5;
/// Frühestens nach dieser Zeit ein neuer Code für dasselbe Konto (Schutz vor Mailflut).
pub const ABSTAND: i64 = 60;
/// Zeichen der Codes: ohne 0/O/1/I/L.
const ALPHABET: &[u8] = b"23456789ABCDEFGHJKMNPQRSTUVWXYZ";

const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS ruecksetzen (
  konto INTEGER PRIMARY KEY, hash TEXT NOT NULL, bis INTEGER NOT NULL,
  versuche INTEGER NOT NULL DEFAULT 0, erstellt INTEGER NOT NULL)";

/// Einheitliche Antwort auf „vergessen“, egal ob es das Konto gibt.
pub const GESENDET: &str =
    "Wenn es zu diesem Namen oder dieser E-Mail ein Konto gibt, ist ein Code unterwegs. Er gilt 30 Minuten.";
const FALSCH: &str = "Code falsch oder abgelaufen";

fn sha(t: &str) -> String {
    hex::encode(Sha256::digest(t.trim().to_ascii_uppercase().as_bytes()))
}

fn neuer_code() -> String {
    use rand::Rng;
    let mut r = rand::thread_rng();
    let z: String = (0..8).map(|_| ALPHABET[r.gen_range(0..ALPHABET.len())] as char).collect();
    format!("{}-{}", &z[..4], &z[4..])
}

/// Code für das Konto zu `wer` (Name oder E-Mail) anlegen. `None`, wenn es kein Konto mit
/// E-Mail gibt oder gerade erst ein Code verschickt wurde; sonst (Konto, Code im Klartext).
pub fn vergessen(z: &Zentrale, wer: &str, t: i64) -> Option<(Konto, String)> {
    let c = db::sperre(&z.db);
    c.execute_batch(SCHEMA).ok()?;
    let (k, _) = db::finden(&c, wer.trim()).ok().flatten()?;
    if k.email.is_empty() {
        return None;
    }
    let vorher: Option<i64> =
        c.query_row("SELECT erstellt FROM ruecksetzen WHERE konto = ?1", [k.id], |r| r.get(0)).optional().ok()?;
    if vorher.is_some_and(|e| t - e < ABSTAND) {
        return None;
    }
    let code = neuer_code();
    c.execute(
        "INSERT OR REPLACE INTO ruecksetzen (konto, hash, bis, versuche, erstellt) VALUES (?1, ?2, ?3, 0, ?4)",
        params![k.id, sha(&code), t + GILT, t],
    )
    .ok()?;
    db::protokollieren(&c, "konto", &format!("{}: Code zum Zurücksetzen angefordert", k.name), t);
    Some((k, code))
}

/// Neues Passwort mit Code setzen. Ein falscher Code zählt als Fehlversuch.
pub fn zuruecksetzen(z: &Zentrale, wer: &str, code: &str, neu: &str, t: i64) -> Result<(), Nein> {
    passwort_pruefen(neu)?;
    let falsch = || Nein(400, FALSCH.into());
    let c = db::sperre(&z.db);
    c.execute_batch(SCHEMA).map_err(|_| Nein(500, "Datenbankfehler".into()))?;
    let (k, _) = db::finden(&c, wer.trim()).ok().flatten().ok_or_else(falsch)?;
    let zeile: Option<(String, i64, i64)> = c
        .query_row("SELECT hash, bis, versuche FROM ruecksetzen WHERE konto = ?1", [k.id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .optional()
        .map_err(|_| Nein(500, "Datenbankfehler".into()))?;
    let Some((hash, bis, versuche)) = zeile else { return Err(falsch()) };
    if bis <= t || versuche >= VERSUCHE {
        let _ = c.execute("DELETE FROM ruecksetzen WHERE konto = ?1", [k.id]);
        return Err(falsch());
    }
    if !bool::from(sha(code).as_bytes().ct_eq(hash.as_bytes())) {
        let _ = c.execute("UPDATE ruecksetzen SET versuche = versuche + 1 WHERE konto = ?1", [k.id]);
        return Err(falsch());
    }
    drop(c);
    let neu_hash = hashen(neu);
    let c = db::sperre(&z.db);
    passwort_setzen(&c, k.id, &neu_hash).map_err(|_| Nein(500, "Datenbankfehler".into()))?;
    let _ = c.execute("DELETE FROM ruecksetzen WHERE konto = ?1", [k.id]);
    db::protokollieren(&c, "konto", &format!("{}: Passwort per E-Mail-Code zurückgesetzt", k.name), t);
    Ok(())
}

/// Neuer Hash; die Kontoversion steigt, damit alle ausgestellten Tokens verfallen.
fn passwort_setzen(c: &Connection, id: i64, hash: &str) -> rusqlite::Result<()> {
    c.execute("UPDATE konten SET hash = ?2, version = version + 1 WHERE id = ?1", params![id, hash]).map(|_| ())
}

#[cfg(test)]
#[path = "ruecksetzen_tests.rs"]
mod tests;
