//! `npv-liste betreiber [aus]`: Betreiberzugang für das Web-Dashboard einrichten oder abschalten.
//! Das Passwort erzeugt das Programm selbst; gespeichert wird erst, wenn ein Code aus der
//! Authenticator-App passt. Jede Neueinrichtung beendet alle offenen Sitzungen.
use super::zugang;
use crate::db;
use crate::zentrale::App;
use std::io::{BufRead, Write};

/// Läuft im Terminal; liefert den Text für den Abschluss oder einen Fehler.
pub fn ausfuehren(app: &App, args: &[String], ein: &mut dyn BufRead, aus: &mut dyn Write) -> Result<String, String> {
    let c = db::sperre(&app.db);
    if args.first().map(String::as_str) == Some("aus") {
        zugang::entfernen(&c).map_err(|e| e.to_string())?;
        db::protokollieren(&c, "betrieb", "Web-Zugang des Betreibers abgeschaltet", crate::jetzt());
        return Ok("Web-Zugang abgeschaltet.".into());
    }
    let (neu, passwort) = zugang::neu(zugang::laden(&c).as_ref());
    drop(c);
    let w = |aus: &mut dyn Write, t: &str| writeln!(aus, "{t}").map_err(|e| e.to_string());
    w(aus, "1. Diesen QR-Code mit einer Authenticator-App scannen (oder das Geheimnis eintippen):")?;
    w(aus, &qr(&zugang::otpauth(&neu)))?;
    w(aus, &format!("   Geheimnis: {}\n", neu.totp))?;
    for _ in 0..3 {
        write!(aus, "2. Sechsstelligen Code aus der App eingeben: ").map_err(|e| e.to_string())?;
        aus.flush().map_err(|e| e.to_string())?;
        let mut zeile = String::new();
        if ein.read_line(&mut zeile).map_err(|e| e.to_string())? == 0 {
            return Err("abgebrochen".into());
        }
        if let Some(s) = zugang::schritt(&neu, &zeile, crate::jetzt()) {
            let c = db::sperre(&app.db);
            zugang::speichern(&c, &zugang::Betreiber { schritt: s, ..neu }).map_err(|e| e.to_string())?;
            db::protokollieren(&c, "betrieb", "Web-Zugang des Betreibers neu eingerichtet", crate::jetzt());
            return Ok(format!(
                "Eingerichtet. Passwort (wird nur jetzt angezeigt, sicher aufbewahren):\n\n    {passwort}\n\n\
                 Anmelden: Passwort + aktueller Code. Alte Sitzungen gelten nicht mehr."
            ));
        }
        w(aus, "   Code passt nicht (Uhrzeit von Handy und Server prüfen).")?;
    }
    Err("dreimal falscher Code, nichts geändert".into())
}

/// QR-Code als Blockgrafik fürs Terminal.
fn qr(text: &str) -> String {
    qrcode::QrCode::new(text.as_bytes())
        .map(|q| q.render::<qrcode::render::unicode::Dense1x2>().quiet_zone(true).build())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn einrichten_nur_mit_passendem_code() {
        let dir = tempfile::tempdir().unwrap();
        let app = crate::zentrale::Zentrale::oeffnen_mit(dir.path().to_str().unwrap(), "").unwrap();
        let mut aus = Vec::new();
        let r = ausfuehren(&app, &[], &mut "000000\n111111\n222222\n".as_bytes(), &mut aus);
        assert!(r.is_err() && zugang::laden(&db::sperre(&app.db)).is_none(), "falsche Codes speichern nichts");
        let text = String::from_utf8(aus).unwrap();
        assert!(text.contains("Geheimnis: ") && text.contains('█'));
        assert!(ausfuehren(&app, &["aus".into()], &mut "".as_bytes(), &mut Vec::new()).is_ok());
    }
}
