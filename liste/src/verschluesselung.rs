//! Verschlüsselte Datenbank (SQLCipher, AES-256). Der Schlüssel kommt aus
//! `NPL_DB_SCHLUESSEL` (≥ 32 Zeichen) und liegt nie im Datenvolume. Eine vorhandene
//! unverschlüsselte Datenbank wird beim ersten Start mit Schlüssel umgeschrieben.
use rusqlite::Connection;

pub const MIN_LAENGE: usize = 32;

/// Rohschlüssel (64 Hex-Zeichen) aus dem Geheimnis; `None` ohne Geheimnis.
pub fn aus_geheimnis(geheimnis: &str) -> Result<Option<String>, String> {
    if geheimnis.is_empty() {
        return Ok(None);
    }
    if geheimnis.chars().count() < MIN_LAENGE {
        return Err(format!("NPL_DB_SCHLUESSEL ist kürzer als {MIN_LAENGE} Zeichen"));
    }
    use sha2::Digest;
    Ok(Some(hex::encode(sha2::Sha256::digest(geheimnis.as_bytes()))))
}

fn pragma_key(roh: &str) -> String {
    format!("x'{roh}'")
}

fn schluessel_setzen(c: &Connection, roh: &str) -> rusqlite::Result<()> {
    c.pragma_update(None, "key", pragma_key(roh))
}

fn lesbar(c: &Connection) -> bool {
    c.query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get::<_, i64>(0)).is_ok()
}

/// Öffnet `pfad`; mit Schlüssel verschlüsselt (und migriert eine Klartext-Datei).
pub fn oeffnen(pfad: &str, roh: Option<&str>) -> Result<Connection, String> {
    let c = Connection::open(pfad).map_err(|e| e.to_string())?;
    let Some(roh) = roh else {
        return if lesbar(&c) { Ok(c) } else { Err("Datenbank verschlüsselt, NPL_DB_SCHLUESSEL fehlt".into()) };
    };
    schluessel_setzen(&c, roh).map_err(|e| e.to_string())?;
    if lesbar(&c) {
        return Ok(c);
    }
    drop(c);
    let klar = Connection::open(pfad).map_err(|e| e.to_string())?;
    if !lesbar(&klar) {
        return Err("Datenbank lässt sich mit NPL_DB_SCHLUESSEL nicht öffnen (falscher Schlüssel?)".into());
    }
    let neu = format!("{pfad}.verschluesselt");
    exportieren(&klar, &neu, roh).map_err(|e| format!("Umschreiben: {e}"))?;
    drop(klar);
    for rest in ["-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{pfad}{rest}"));
    }
    std::fs::rename(&neu, pfad).map_err(|e| e.to_string())?;
    tracing::info!("Datenbank verschlüsselt: {pfad}");
    let c = Connection::open(pfad).map_err(|e| e.to_string())?;
    schluessel_setzen(&c, roh).map_err(|e| e.to_string())?;
    Ok(c)
}

/// Schreibt eine Kopie von `c` nach `ziel`, mit `roh` verschlüsselt (sonst Klartext).
pub fn exportieren(c: &Connection, ziel: &str, roh: &str) -> rusqlite::Result<()> {
    let _ = std::fs::remove_file(ziel);
    c.execute("ATTACH DATABASE ?1 AS ziel KEY ?2", rusqlite::params![ziel, format!("x'{roh}'")]).or_else(|_| {
        c.execute_batch(&format!("ATTACH DATABASE '{}' AS ziel KEY \"{}\"", ziel.replace('\'', "''"), pragma_key(roh)))
            .map(|_| 0)
    })?;
    c.query_row("SELECT sqlcipher_export('ziel')", [], |_| Ok(()))?;
    c.execute_batch("DETACH DATABASE ziel")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn klartext_wird_verschluesselt() {
        let o = tempfile::tempdir().unwrap();
        let pfad = o.path().join("k.db").to_str().unwrap().to_string();
        let c = Connection::open(&pfad).unwrap();
        c.execute_batch("CREATE TABLE t (x TEXT); INSERT INTO t VALUES ('geheim-123');").unwrap();
        drop(c);
        let roh = aus_geheimnis(&"s".repeat(40)).unwrap().unwrap();
        let c = oeffnen(&pfad, Some(&roh)).unwrap();
        let x: String = c.query_row("SELECT x FROM t", [], |r| r.get(0)).unwrap();
        assert_eq!(x, "geheim-123");
        drop(c);
        let roh_datei = std::fs::read(&pfad).unwrap();
        assert!(!roh_datei.windows(10).any(|w| w == b"geheim-123"), "kein Klartext in der Datei");
        assert!(oeffnen(&pfad, None).is_err(), "ohne Schlüssel unlesbar");
        let falsch = aus_geheimnis(&"f".repeat(40)).unwrap().unwrap();
        assert!(oeffnen(&pfad, Some(&falsch)).is_err(), "falscher Schlüssel");
        assert!(aus_geheimnis("kurz").is_err());
    }
}
