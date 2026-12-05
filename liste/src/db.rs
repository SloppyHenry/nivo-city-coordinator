//! Dauerhafte Daten des Koordinators in SQLite: Konten, Sperren, Protokoll, Verlauf.
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::sync::{Arc, Mutex};

pub type Db = Arc<Mutex<Connection>>;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS konten (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL UNIQUE COLLATE NOCASE,
  email TEXT UNIQUE COLLATE NOCASE,
  hash TEXT NOT NULL,
  erstellt INTEGER NOT NULL,
  zuletzt INTEGER NOT NULL DEFAULT 0,
  anmeldungen INTEGER NOT NULL DEFAULT 0,
  gesperrt_bis INTEGER NOT NULL DEFAULT 0,
  sperrgrund TEXT NOT NULL DEFAULT '',
  version INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS protokoll (
  id INTEGER PRIMARY KEY, zeit INTEGER NOT NULL, art TEXT NOT NULL, text TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS verlauf (
  zeit INTEGER PRIMARY KEY, server INTEGER NOT NULL, spieler INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS geheimnisse (name TEXT PRIMARY KEY, wert BLOB NOT NULL);
CREATE TABLE IF NOT EXISTS einstellungen (name TEXT PRIMARY KEY, wert TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS versionen (
  tag INTEGER NOT NULL, adresse TEXT NOT NULL, version TEXT NOT NULL, PRIMARY KEY (tag, adresse)
);
CREATE TABLE IF NOT EXISTS server_codes (
  id TEXT PRIMARY KEY, code TEXT NOT NULL UNIQUE, zeit INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS server_sperren (
  adresse TEXT PRIMARY KEY, grund TEXT NOT NULL, zeit INTEGER NOT NULL
);
";

/// Sperre „für immer“ (Unix-Zeit weit in der Zukunft).
pub const FUER_IMMER: i64 = i64::MAX / 2;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Konto {
    pub id: i64,
    pub name: String,
    pub email: String,
    pub erstellt: i64,
    pub zuletzt: i64,
    pub anmeldungen: i64,
    pub gesperrt_bis: i64,
    pub sperrgrund: String,
    pub version: i64,
}

/// Öffnet die Datenbank; mit `roh` (Schlüssel aus [`crate::verschluesselung`]) verschlüsselt.
pub fn oeffnen(pfad: &str, roh: Option<&str>) -> Result<Db, String> {
    let c = crate::verschluesselung::oeffnen(pfad, roh)?;
    einrichten(&c).map_err(|e| e.to_string())?;
    Ok(Arc::new(Mutex::new(c)))
}

fn einrichten(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON;")?;
    c.execute_batch(SCHEMA)?;
    // Spalten späterer Versionen nachtragen (Fehler = gibt es schon).
    let _ = c.execute("ALTER TABLE konten ADD COLUMN datenschutz INTEGER NOT NULL DEFAULT 0", []);
    Ok(())
}

pub fn sperre(db: &Db) -> std::sync::MutexGuard<'_, Connection> {
    db.lock().unwrap_or_else(|e| e.into_inner())
}

const SPALTEN: &str =
    "id, name, COALESCE(email, ''), erstellt, zuletzt, anmeldungen, gesperrt_bis, sperrgrund, version";

fn konto(r: &rusqlite::Row) -> rusqlite::Result<Konto> {
    Ok(Konto {
        id: r.get(0)?,
        name: r.get(1)?,
        email: r.get(2)?,
        erstellt: r.get(3)?,
        zuletzt: r.get(4)?,
        anmeldungen: r.get(5)?,
        gesperrt_bis: r.get(6)?,
        sperrgrund: r.get(7)?,
        version: r.get(8)?,
    })
}

/// Legt ein Konto an; `None`, wenn Name oder E-Mail schon vergeben sind.
pub fn anlegen(c: &Connection, name: &str, email: &str, hash: &str, t: i64) -> rusqlite::Result<Option<i64>> {
    let email = (!email.is_empty()).then_some(email);
    match c.execute(
        "INSERT INTO konten (name, email, hash, erstellt, datenschutz) VALUES (?1, ?2, ?3, ?4, ?4)",
        params![name, email, hash, t],
    ) {
        Ok(_) => Ok(Some(c.last_insert_rowid())),
        Err(rusqlite::Error::SqliteFailure(e, _)) if e.code == rusqlite::ErrorCode::ConstraintViolation => Ok(None),
        Err(e) => Err(e),
    }
}

/// Konto samt Passwort-Hash nach Name oder E-Mail.
pub fn finden(c: &Connection, name_oder_email: &str) -> rusqlite::Result<Option<(Konto, String)>> {
    let sql = format!("SELECT {SPALTEN}, hash FROM konten WHERE name = ?1 OR email = ?1 LIMIT 1");
    c.query_row(&sql, [name_oder_email], |r| Ok((konto(r)?, r.get(9)?))).optional()
}

pub fn holen(c: &Connection, id: i64) -> rusqlite::Result<Option<Konto>> {
    c.query_row(&format!("SELECT {SPALTEN} FROM konten WHERE id = ?1"), [id], konto).optional()
}

/// Suche nach Teil von Name oder E-Mail, neueste zuerst.
pub fn suchen(c: &Connection, q: &str, max: i64) -> rusqlite::Result<Vec<Konto>> {
    let muster = format!("%{}%", q.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
    let sql = format!(
        "SELECT {SPALTEN} FROM konten WHERE name LIKE ?1 ESCAPE '\\' OR email LIKE ?1 ESCAPE '\\' \
         ORDER BY zuletzt DESC, id DESC LIMIT ?2"
    );
    let mut s = c.prepare(&sql)?;
    let v = s.query_map(params![muster, max], konto)?.collect();
    v
}

pub fn angemeldet(c: &Connection, id: i64, t: i64) -> rusqlite::Result<()> {
    c.execute("UPDATE konten SET zuletzt = ?2, anmeldungen = anmeldungen + 1 WHERE id = ?1", params![id, t])?;
    Ok(())
}

/// Sperrt (bis > jetzt) oder entsperrt (bis = 0); macht alle Tokens ungültig.
pub fn sperren(c: &Connection, id: i64, bis: i64, grund: &str) -> rusqlite::Result<bool> {
    let n = c.execute(
        "UPDATE konten SET gesperrt_bis = ?2, sperrgrund = ?3, version = version + 1 WHERE id = ?1",
        params![id, bis, grund],
    )?;
    Ok(n == 1)
}

/// IDs der Konten, die gerade gesperrt sind (für die Spielserver).
pub fn gesperrte(c: &Connection, t: i64) -> rusqlite::Result<Vec<i64>> {
    let mut s = c.prepare("SELECT id FROM konten WHERE gesperrt_bis > ?1 ORDER BY id")?;
    let v = s.query_map([t], |r| r.get(0))?.collect();
    v
}

/// Konto-ID → Version, nur für Konten mit Version > 0 (Sperre/Passwortwechsel). Damit
/// verwerfen Spielserver ältere Tokens dieser Konten.
pub fn versionen(c: &Connection) -> rusqlite::Result<Vec<(i64, i64)>> {
    let mut s = c.prepare("SELECT id, version FROM konten WHERE version > 0 ORDER BY id")?;
    let v = s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect();
    v
}

pub fn protokollieren(c: &Connection, art: &str, text: &str, t: i64) {
    let _ = c.execute("INSERT INTO protokoll (zeit, art, text) VALUES (?1, ?2, ?3)", params![t, art, text]);
    let _ = c.execute("DELETE FROM protokoll WHERE zeit < ?1", [t - 90 * 86400]);
}

#[derive(Debug, Clone, Serialize)]
pub struct Zeile {
    pub zeit: i64,
    pub art: String,
    pub text: String,
}

pub fn protokoll(c: &Connection, max: i64) -> rusqlite::Result<Vec<Zeile>> {
    let mut s = c.prepare("SELECT zeit, art, text FROM protokoll ORDER BY id DESC LIMIT ?1")?;
    let v = s.query_map([max], |r| Ok(Zeile { zeit: r.get(0)?, art: r.get(1)?, text: r.get(2)? }))?.collect();
    v
}

/// Ein Messpunkt je Minute; älter als 7 Tage fällt weg.
pub fn messen(c: &Connection, server: i64, spieler: i64, t: i64) {
    let minute = t / 60 * 60;
    let _ = c.execute("INSERT OR REPLACE INTO verlauf VALUES (?1, ?2, ?3)", params![minute, server, spieler]);
    let _ = c.execute("DELETE FROM verlauf WHERE zeit < ?1", [t - 7 * 86400]);
}

pub fn verlauf(c: &Connection, seit: i64) -> rusqlite::Result<Vec<(i64, i64, i64)>> {
    let mut s = c.prepare("SELECT zeit, server, spieler FROM verlauf WHERE zeit >= ?1 ORDER BY zeit")?;
    let v = s.query_map([seit], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect();
    v
}

pub fn zahl(c: &Connection, sql: &str, t: i64) -> i64 {
    c.query_row(sql, [t], |r| r.get(0)).unwrap_or(0)
}

pub fn server_sperren(c: &Connection, adresse: &str, grund: &str, t: i64) -> rusqlite::Result<()> {
    c.execute("INSERT OR REPLACE INTO server_sperren VALUES (?1, ?2, ?3)", params![adresse, grund, t])?;
    Ok(())
}

pub fn server_entsperren(c: &Connection, adresse: &str) -> rusqlite::Result<bool> {
    Ok(c.execute("DELETE FROM server_sperren WHERE adresse = ?1", [adresse])? == 1)
}

pub fn gesperrte_server(c: &Connection) -> rusqlite::Result<Vec<(String, String, i64)>> {
    let mut s = c.prepare("SELECT adresse, grund, zeit FROM server_sperren ORDER BY zeit DESC")?;
    let v = s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect();
    v
}

/// Löscht ein Konto und ersetzt seinen Namen im Protokoll; true, wenn es das Konto gab.
pub fn loeschen(c: &Connection, id: i64) -> rusqlite::Result<bool> {
    let Some(k) = holen(c, id)? else { return Ok(false) };
    c.execute("DELETE FROM konten WHERE id = ?1", [id])?;
    c.execute("UPDATE protokoll SET text = replace(text, ?1, '[gelöscht]')", [&k.name])?;
    if !k.email.is_empty() {
        c.execute("UPDATE protokoll SET text = replace(text, ?1, '[gelöscht]')", [&k.email])?;
    }
    Ok(true)
}

/// Protokollzeilen, die den Namen nennen (für die Datenauskunft).
pub fn protokoll_zu(c: &Connection, name: &str) -> rusqlite::Result<Vec<Zeile>> {
    let mut s = c.prepare("SELECT zeit, art, text FROM protokoll WHERE instr(text, ?1) > 0 ORDER BY id")?;
    let v = s.query_map([name], |r| Ok(Zeile { zeit: r.get(0)?, art: r.get(1)?, text: r.get(2)? }))?.collect();
    v
}

pub fn datenschutz_zeit(c: &Connection, id: i64) -> i64 {
    c.query_row("SELECT datenschutz FROM konten WHERE id = ?1", [id], |r| r.get(0)).unwrap_or(0)
}

/// Schreibt eine in sich stimmige Kopie nach `ziel`, mit demselben Schlüssel wie das Original.
pub fn sichern(c: &Connection, ziel: &str, roh: Option<&str>) -> rusqlite::Result<()> {
    match roh {
        Some(roh) => crate::verschluesselung::exportieren(c, ziel, roh),
        None => {
            let _ = std::fs::remove_file(ziel);
            c.execute("VACUUM INTO ?1", [ziel]).map(|_| ())
        }
    }
}

pub fn geheimnis(c: &Connection, name: &str) -> Option<Vec<u8>> {
    c.query_row("SELECT wert FROM geheimnisse WHERE name = ?1", [name], |r| r.get(0)).optional().ok().flatten()
}

pub fn geheimnis_setzen(c: &Connection, name: &str, wert: &[u8]) -> rusqlite::Result<()> {
    c.execute("INSERT OR REPLACE INTO geheimnisse VALUES (?1, ?2)", params![name, wert]).map(|_| ())
}

pub fn einstellung(c: &Connection, name: &str) -> String {
    c.query_row("SELECT wert FROM einstellungen WHERE name = ?1", [name], |r| r.get(0)).unwrap_or_default()
}

pub fn einstellung_setzen(c: &Connection, name: &str, wert: &str) -> rusqlite::Result<()> {
    c.execute("INSERT OR REPLACE INTO einstellungen VALUES (?1, ?2)", params![name, wert]).map(|_| ())
}

/// Merkt sich je Tag, mit welcher Version eine Server-Adresse gemeldet hat (90 Tage).
pub fn version_merken(c: &Connection, adresse: &str, version: &str, t: i64) {
    let tag = t / 86400 * 86400;
    let _ = c.execute("INSERT OR REPLACE INTO versionen VALUES (?1, ?2, ?3)", params![tag, adresse, version]);
    let _ = c.execute("DELETE FROM versionen WHERE tag < ?1", [t - 90 * 86400]);
}

/// Je Tag und Version die Zahl der Server, seit `seit`.
pub fn versionsverlauf(c: &Connection, seit: i64) -> rusqlite::Result<Vec<(i64, String, i64)>> {
    let mut s = c.prepare(
        "SELECT tag, version, COUNT(*) FROM versionen WHERE tag >= ?1 GROUP BY tag, version ORDER BY tag, version",
    )?;
    let v = s.query_map([seit], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect();
    v
}

/// Einladungscode einer Server-ID speichern (ersetzt den alten).
pub fn code_speichern(c: &Connection, id: &str, code: &str, t: i64) -> rusqlite::Result<()> {
    c.execute("INSERT OR REPLACE INTO server_codes VALUES (?1, ?2, ?3)", params![id, code, t]).map(|_| ())
}

/// Alle (ID, Code).
pub fn codes(c: &Connection) -> rusqlite::Result<Vec<(String, String)>> {
    let mut s = c.prepare("SELECT id, code FROM server_codes")?;
    let v = s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect();
    v
}
