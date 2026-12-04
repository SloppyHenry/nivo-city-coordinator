//! Datenschutz: Hinweis, Konto löschen, Datenauskunft, Sicherung.
use crate::db;
use crate::konten::{self, Nein};
use crate::zentrale::Zentrale;
use serde_json::{json, Value};

/// Standardtext, solange keine eigene Datei (`NPL_DATENSCHUTZ`) hinterlegt ist.
pub const HINWEIS: &str = include_str!("../../deploy/datenschutz.txt");

/// Hinweis aus `NPL_DATENSCHUTZ` (Pfad) oder der eingebaute Text.
pub fn hinweis() -> String {
    std::env::var("NPL_DATENSCHUTZ")
        .ok()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .unwrap_or_else(|| HINWEIS.to_string())
}

/// Prüft Name/E-Mail und Passwort und liefert das Konto (für Löschen ohne gültiges Token).
fn bestaetigen(z: &Zentrale, wer: &str, passwort: &str, t: i64) -> Result<db::Konto, Nein> {
    konten::anmelden_ohne_sperre(z, wer, passwort, t)
}

/// Löscht das eigene Konto (Name oder E-Mail plus Passwort). Auch gesperrte Konten dürfen das.
pub fn loeschen(z: &Zentrale, wer: &str, passwort: &str, t: i64) -> Result<(), Nein> {
    let k = bestaetigen(z, wer, passwort, t)?;
    let c = db::sperre(&z.db);
    db::loeschen(&c, k.id).map_err(|_| Nein(500, "Datenbankfehler".into()))?;
    db::protokollieren(&c, "konto", &format!("Konto #{} vom Inhaber gelöscht", k.id), t);
    Ok(())
}

/// Alles, was der Koordinator zu einem Konto speichert (ohne Passwort-Hash).
pub fn auskunft(z: &Zentrale, wer: &str, passwort: &str, t: i64) -> Result<Value, Nein> {
    let k = bestaetigen(z, wer, passwort, t)?;
    let c = db::sperre(&z.db);
    let zeilen = db::protokoll_zu(&c, &k.name).unwrap_or_default();
    Ok(json!({
        "konto": k,
        "datenschutz_bestaetigt": db::datenschutz_zeit(&c, k.id),
        "protokoll": zeilen,
        "hinweis": "Passwörter speichert der Koordinator nur als Argon2-Hash. Spielstände, Figuren und Chat liegen beim jeweiligen Spielserver.",
    }))
}

/// Sicherung nach `<daten>/sicherung/`: Datenbank als stimmige Kopie plus Signierschlüssel.
pub fn sichern(z: &Zentrale, t: i64) -> Result<String, String> {
    let ordner = format!("{}/sicherung", z.daten);
    std::fs::create_dir_all(&ordner).map_err(|e| e.to_string())?;
    db::sichern(&db::sperre(&z.db), &format!("{ordner}/koordinator.db")).map_err(|e| e.to_string())?;
    std::fs::copy(format!("{}/token.key", z.daten), format!("{ordner}/token.key")).map_err(|e| e.to_string())?;
    db::protokollieren(&db::sperre(&z.db), "sicherung", "Sicherung geschrieben", t);
    Ok(ordner)
}

/// Tägliche Sicherung nach `NPL_SICHERUNG/<datum>/`, behält die letzten `behalten` Stände.
pub fn sichern_nach(z: &Zentrale, wurzel: &str, behalten: usize, t: i64) -> Result<String, String> {
    let quelle = sichern(z, t)?;
    let stand = format!("{wurzel}/{}", t / 86400 * 86400);
    std::fs::create_dir_all(&stand).map_err(|e| e.to_string())?;
    for datei in ["koordinator.db", "token.key"] {
        std::fs::copy(format!("{quelle}/{datei}"), format!("{stand}/{datei}")).map_err(|e| e.to_string())?;
    }
    let mut alle: Vec<_> = std::fs::read_dir(wurzel).map_err(|e| e.to_string())?.flatten().map(|e| e.path()).collect();
    alle.sort();
    for alt in alle.iter().rev().skip(behalten) {
        let _ = std::fs::remove_dir_all(alt);
    }
    Ok(stand)
}
