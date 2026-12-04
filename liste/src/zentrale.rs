//! Gemeinsamer Zustand des Koordinators: Serverliste (Speicher), Datenbank, Schlüssel.
use crate::{db, Geteilt, Liste};
use ed25519_dalek::SigningKey;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

pub struct Zentrale {
    pub liste: Geteilt,
    pub db: db::Db,
    pub schluessel: SigningKey,
    /// Hash für nicht vorhandene Konten (gleiche Rechenzeit wie ein echter Vergleich).
    pub attrappe: String,
    /// IP → (Minute, Anzahl) für Anmelden und Registrieren.
    pub bremse: Mutex<HashMap<String, (i64, u32)>>,
    pub start: i64,
    /// Ordner für Datenbank, Schlüssel und Sicherung.
    pub daten: String,
    /// Rohschlüssel der Datenbank (für verschlüsselte Sicherungen); `None` = Klartext.
    pub db_roh: Option<String>,
}

pub type App = Arc<Zentrale>;

/// Anmeldeversuche je IP und Minute.
const VERSUCHE_JE_MINUTE: u32 = 10;

impl Zentrale {
    /// Öffnet Datenbank und Schlüssel im Ordner `daten`; verschlüsselt, wenn
    /// `NPL_DB_SCHLUESSEL` gesetzt ist.
    pub fn oeffnen(daten: &str) -> Result<App, String> {
        Self::oeffnen_mit(daten, &std::env::var("NPL_DB_SCHLUESSEL").unwrap_or_default())
    }

    pub fn oeffnen_mit(daten: &str, geheimnis: &str) -> Result<App, String> {
        std::fs::create_dir_all(daten).map_err(|e| format!("{daten}: {e}"))?;
        let roh = crate::verschluesselung::aus_geheimnis(geheimnis)?;
        let db =
            db::oeffnen(&format!("{daten}/koordinator.db"), roh.as_deref()).map_err(|e| format!("Datenbank: {e}"))?;
        let schluessel = crate::token::schluessel_laden(&db::sperre(&db), &format!("{daten}/token.key"))?;
        Ok(Self::mit(db, schluessel, daten, roh))
    }

    pub fn mit(db: db::Db, schluessel: SigningKey, daten: &str, roh: Option<String>) -> App {
        let mut liste = Liste::default();
        if let Ok(v) = db::gesperrte_server(&db::sperre(&db)) {
            liste.gesperrt = v.into_iter().map(|(a, _, _)| a).collect();
        }
        Arc::new(Zentrale {
            liste: Arc::new(Mutex::new(liste)),
            db,
            schluessel,
            attrappe: crate::konten::hashen("attrappe-ohne-konto"),
            bremse: Mutex::new(HashMap::new()),
            start: crate::jetzt(),
            daten: daten.to_string(),
            db_roh: roh,
        })
    }

    /// false, wenn die IP in dieser Minute schon zu oft versucht hat.
    pub fn darf(&self, ip: &str, t: i64) -> bool {
        let mut b = self.bremse.lock().unwrap_or_else(|e| e.into_inner());
        b.retain(|_, (m, _)| *m >= t / 60);
        let e = b.entry(ip.to_string()).or_insert((t / 60, 0));
        e.1 += 1;
        e.1 <= VERSUCHE_JE_MINUTE
    }

    /// Messpunkt für den Verlauf: aktive Server und Spieler online.
    pub fn messen(&self, t: i64) {
        let alle = self.liste.lock().unwrap_or_else(|e| e.into_inner()).alle(t);
        let spieler: i64 = alle.iter().map(|e| e.spieler).sum();
        db::messen(&db::sperre(&self.db), alle.len() as i64, spieler, t);
    }
}
