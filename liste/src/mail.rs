//! E-Mail über SMTP (lettre, TLS über rustls) für „Passwort vergessen“.
//! Zugang liegt in der (verschlüsselten) Datenbank: Werte in `einstellungen`, das Passwort
//! in `geheimnisse`. Zugangsdaten nie protokollieren und nie ausliefern.
use crate::db;
use lettre::message::header::ContentType;
use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// Gespeicherter Zugang; `passwort` nur beim Setzen (beim Lesen bleibt es leer).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Zugang {
    #[serde(default)]
    pub host: String,
    #[serde(default)]
    pub port: u16,
    /// `tls`, `starttls` oder `keine`.
    #[serde(default)]
    pub sicherheit: String,
    #[serde(default)]
    pub benutzer: String,
    #[serde(default, skip_serializing)]
    pub passwort: String,
    #[serde(default)]
    pub absender: String,
}

const FELDER: [&str; 5] = ["smtp_host", "smtp_port", "smtp_sicherheit", "smtp_benutzer", "smtp_absender"];
const GEHEIM: &str = "smtp_passwort";

impl Zugang {
    pub fn eingerichtet(&self) -> bool {
        !self.host.is_empty() && !self.absender.is_empty()
    }
}

/// Zugang samt Passwort aus der Datenbank.
pub fn laden(c: &Connection) -> Zugang {
    let w = FELDER.map(|f| db::einstellung(c, f));
    Zugang {
        host: w[0].clone(),
        port: w[1].parse().unwrap_or(587),
        sicherheit: if w[2].is_empty() { "starttls".into() } else { w[2].clone() },
        benutzer: w[3].clone(),
        passwort: db::geheimnis(c, GEHEIM).and_then(|b| String::from_utf8(b).ok()).unwrap_or_default(),
        absender: w[4].clone(),
    }
}

/// Speichern; ein leeres Passwort behält das bisherige (es wird nie angezeigt).
pub fn speichern(c: &Connection, z: &Zugang) -> Result<(), String> {
    if !["tls", "starttls", "keine"].contains(&z.sicherheit.as_str()) {
        return Err("Sicherheit: tls, starttls oder keine".into());
    }
    if !z.absender.is_empty() && z.absender.parse::<lettre::message::Mailbox>().is_err() {
        return Err("Absender ist keine gültige Adresse".into());
    }
    if z.host.len() > 200 || z.host.contains(char::is_whitespace) {
        return Err("Host ungültig".into());
    }
    let w = [z.host.clone(), z.port.to_string(), z.sicherheit.clone(), z.benutzer.clone(), z.absender.clone()];
    for (f, v) in FELDER.iter().zip(w) {
        db::einstellung_setzen(c, f, &v).map_err(|e| e.to_string())?;
    }
    if !z.passwort.is_empty() {
        db::geheimnis_setzen(c, GEHEIM, z.passwort.as_bytes()).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn transport(z: &Zugang) -> Result<AsyncSmtpTransport<Tokio1Executor>, String> {
    let b = match z.sicherheit.as_str() {
        "tls" => AsyncSmtpTransport::<Tokio1Executor>::relay(&z.host).map_err(|e| e.to_string())?,
        "starttls" => AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&z.host).map_err(|e| e.to_string())?,
        _ => AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&z.host),
    };
    let b = b.port(z.port).timeout(Some(Duration::from_secs(15)));
    let b =
        if z.benutzer.is_empty() { b } else { b.credentials(Credentials::new(z.benutzer.clone(), z.passwort.clone())) };
    Ok(b.build())
}

/// Eine Textmail senden; der Fehlertext enthält nie Zugangsdaten.
pub async fn senden(z: &Zugang, an: &str, betreff: &str, text: &str) -> Result<(), String> {
    if !z.eingerichtet() {
        return Err("E-Mail ist nicht eingerichtet".into());
    }
    let von = z.absender.parse().map_err(|_| "Absender ist keine gültige Adresse".to_string())?;
    let an = an.parse().map_err(|_| "Empfänger ist keine gültige Adresse".to_string())?;
    let m = Message::builder()
        .from(von)
        .to(an)
        .subject(betreff)
        .header(ContentType::TEXT_PLAIN)
        .body(text.to_string())
        .map_err(|e| e.to_string())?;
    transport(z)?.send(m).await.map(|_| ()).map_err(|e| format!("SMTP: {e}"))
}

/// Text der Mail mit dem Code zum Zurücksetzen.
pub fn ruecksetz_text(name: &str, code: &str) -> String {
    format!(
        "Hallo {name},\n\nfür dein Nivo-City-Konto wurde ein neues Passwort angefordert.\n\
         Gib im Spiel unter „Passwort vergessen“ diesen Code ein:\n\n    {code}\n\n\
         Der Code gilt 30 Minuten und nur einmal. Wenn du das nicht warst, kannst du\n\
         diese Mail ignorieren; dein Passwort bleibt dann unverändert.\n\nNivo City\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speichern_und_laden_ohne_passwort_zu_verlieren() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(
            "CREATE TABLE einstellungen (name TEXT PRIMARY KEY, wert TEXT NOT NULL);
             CREATE TABLE geheimnisse (name TEXT PRIMARY KEY, wert BLOB NOT NULL);",
        )
        .unwrap();
        assert!(!laden(&c).eingerichtet());
        let mut z = Zugang {
            host: "smtp.example.org".into(),
            port: 465,
            sicherheit: "tls".into(),
            benutzer: "u".into(),
            passwort: "geheim".into(),
            absender: "Nivo City <noreply@example.org>".into(),
        };
        speichern(&c, &z).unwrap();
        z.passwort.clear();
        z.port = 587;
        speichern(&c, &z).unwrap();
        let l = laden(&c);
        assert!(l.eingerichtet());
        assert_eq!((l.port, l.passwort.as_str()), (587, "geheim"), "leeres Passwort behält das alte");
        assert!(!serde_json::to_string(&l).unwrap().contains("geheim"), "Passwort wird nie ausgeliefert");
        assert!(speichern(&c, &Zugang { sicherheit: "egal".into(), ..l.clone() }).is_err());
        assert!(speichern(&c, &Zugang { absender: "kaputt".into(), ..l }).is_err());
    }
}
