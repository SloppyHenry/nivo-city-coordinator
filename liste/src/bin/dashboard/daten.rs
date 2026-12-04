//! Holt die Daten von der Verwaltungs-Schnittstelle des Koordinators.
use serde_json::{json, Value};
use std::time::Duration;

pub struct Quelle {
    basis: String,
    http: reqwest::blocking::Client,
}

impl Quelle {
    pub fn neu() -> Quelle {
        let basis = std::env::var("NPL_ADMIN_URL").unwrap_or_else(|_| "http://127.0.0.1:24571".into());
        let http = reqwest::blocking::Client::builder().timeout(Duration::from_secs(5)).build().expect("HTTP-Client");
        Quelle { basis: basis.trim_end_matches('/').to_string(), http }
    }

    pub fn basis(&self) -> &str {
        &self.basis
    }

    fn holen(&self, weg: &str) -> Result<Value, String> {
        let r = self.http.get(format!("{}{weg}", self.basis)).send().map_err(|e| e.to_string())?;
        r.json().map_err(|e| e.to_string())
    }

    fn senden(&self, weg: &str, v: Value) -> Result<Value, String> {
        let r = self.http.post(format!("{}{weg}", self.basis)).json(&v).send().map_err(|e| e.to_string())?;
        let ok = r.status().is_success();
        let v: Value = r.json().unwrap_or_default();
        if ok {
            Ok(v)
        } else {
            Err(v["text"].as_str().unwrap_or("abgelehnt").to_string())
        }
    }

    pub fn status(&self) -> Result<Value, String> {
        self.holen("/admin/status")
    }

    pub fn konten(&self, q: &str) -> Result<Vec<Value>, String> {
        let q: String = q
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || "@.-_".contains(c) {
                    c.to_string()
                } else {
                    format!("%{:02X}", c as u32 & 0xff)
                }
            })
            .collect();
        Ok(self.holen(&format!("/admin/konten?q={q}"))?["konten"].as_array().cloned().unwrap_or_default())
    }

    pub fn protokoll(&self) -> Result<Vec<Value>, String> {
        Ok(self.holen("/admin/protokoll")?["zeilen"].as_array().cloned().unwrap_or_default())
    }

    pub fn konto_sperren(&self, id: i64, tage: i64, grund: &str) -> Result<Value, String> {
        self.senden(&format!("/admin/konten/{id}/sperren"), json!({"tage": tage, "grund": grund}))
    }

    pub fn konto_entsperren(&self, id: i64) -> Result<Value, String> {
        self.senden(&format!("/admin/konten/{id}/entsperren"), json!({}))
    }

    /// Code-Mail zum Zurücksetzen des Passworts (braucht eingerichtete E-Mail).
    pub fn konto_zuruecksetzen(&self, id: i64) -> Result<Value, String> {
        self.senden(&format!("/admin/konten/{id}/zuruecksetzen"), json!({}))
    }

    pub fn version_setzen(&self, version: &str, hinweis: &str) -> Result<Value, String> {
        self.senden("/admin/version", json!({"version": version, "hinweis": hinweis}))
    }

    pub fn konto_loeschen(&self, id: i64) -> Result<Value, String> {
        self.senden(&format!("/admin/konten/{id}/loeschen"), json!({}))
    }

    pub fn server_sperren(&self, adresse: &str, grund: &str) -> Result<Value, String> {
        self.senden("/admin/server/sperren", json!({"adresse": adresse, "grund": grund}))
    }

    pub fn server_entsperren(&self, adresse: &str) -> Result<Value, String> {
        self.senden("/admin/server/entsperren", json!({"adresse": adresse}))
    }
}

/// Unix-Zeit als „2026-12-03 21:40“ (UTC).
pub fn datum(t: i64) -> String {
    if t <= 0 {
        return "–".into();
    }
    if t >= i64::MAX / 4 {
        return "dauerhaft".into();
    }
    let (tage, rest) = (t.div_euclid(86400), t.rem_euclid(86400));
    // Tage seit 1970 → Datum (Howard Hinnant, civil_from_days).
    let z = tage + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}", rest / 3600, rest % 3600 / 60)
}

/// Abstand als „vor 5 min“.
pub fn alter(jetzt: i64, t: i64) -> String {
    if t <= 0 {
        return "nie".into();
    }
    let s = (jetzt - t).max(0);
    match s {
        0..=59 => format!("vor {s} s"),
        60..=3599 => format!("vor {} min", s / 60),
        3600..=86399 => format!("vor {} h", s / 3600),
        _ => format!("vor {} d", s / 86400),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn datum_stimmt() {
        assert_eq!(super::datum(0), "–");
        assert_eq!(super::datum(1_796_334_000), "2026-12-03 21:40");
        assert_eq!(super::datum(951_782_400), "2000-02-29 00:00");
    }
}
