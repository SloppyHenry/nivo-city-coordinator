//! Zentrale Konten: Registrieren, Anmelden, Token erneuern. Alles Spielbezogene
//! (Figuren, Geld, Rollen, Bann je Server) bleibt beim jeweiligen Spielserver.
use crate::db::{self, Konto};
use crate::token::{self, Inhalt};
use crate::zentrale::Zentrale;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;

/// Abgelehnt: HTTP-Status und Text für den Spieler.
#[derive(Debug, PartialEq)]
pub struct Nein(pub u16, pub String);

fn nein(code: u16, t: &str) -> Nein {
    Nein(code, t.to_string())
}

pub fn name_pruefen(n: &str) -> Result<(), Nein> {
    let ok =
        (3..=20).contains(&n.chars().count()) && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if ok {
        Ok(())
    } else {
        Err(nein(400, "Name: 3 bis 20 Zeichen, nur Buchstaben, Ziffern, _ und -"))
    }
}

pub fn email_pruefen(e: &str) -> Result<(), Nein> {
    let ok = e.is_empty()
        || (e.len() <= 100
            && !e.contains(char::is_whitespace)
            && e.split_once('@').is_some_and(|(a, b)| !a.is_empty() && b.contains('.')));
    if ok {
        Ok(())
    } else {
        Err(nein(400, "E-Mail ungültig"))
    }
}

pub fn passwort_pruefen(p: &str) -> Result<(), Nein> {
    if (8..=200).contains(&p.chars().count()) {
        Ok(())
    } else {
        Err(nein(400, "Passwort: 8 bis 200 Zeichen"))
    }
}

pub fn hashen(p: &str) -> String {
    let salz = SaltString::generate(&mut rand::rngs::OsRng);
    Argon2::default().hash_password(p.as_bytes(), &salz).expect("Argon2").to_string()
}

fn passt(p: &str, hash: &str) -> bool {
    PasswordHash::new(hash).is_ok_and(|h| Argon2::default().verify_password(p.as_bytes(), &h).is_ok())
}

/// Gesperrt? Liefert den Text für den Spieler.
pub fn sperrtext(k: &Konto, t: i64) -> Option<String> {
    (k.gesperrt_bis > t).then(|| {
        let bis =
            if k.gesperrt_bis >= db::FUER_IMMER { "dauerhaft".to_string() } else { format!("bis {}", k.gesperrt_bis) };
        format!("Konto gesperrt ({bis}): {}", k.sperrgrund)
    })
}

/// Präfix der Server mit ID (Fernzugang, RELAY.md); dahinter die Server-ID.
pub const JOIN: &str = "nivo://join/";

/// Zielserver eines Tokens prüfen und vereinheitlichen: leer, eine `ws://`/`wss://`-Adresse
/// oder `nivo://join/<Server-ID>` (ID als Base32 oder Hex, Ergebnis immer Base32 klein).
pub fn ziel(server: &str) -> Result<String, Nein> {
    if let Some(id) = server.strip_prefix(JOIN) {
        let id = crate::vermittlung::id_normal(id).ok_or_else(|| nein(400, "Server-ID ungültig"))?;
        return Ok(format!("{JOIN}{id}"));
    }
    let ok = server.is_empty()
        || (server.len() <= 200
            && ["ws://", "wss://"].iter().any(|p| server.starts_with(p))
            && !server.contains(char::is_whitespace));
    if ok {
        Ok(server.to_string())
    } else {
        Err(nein(400, "server muss eine ws://-, wss://- oder nivo://join/-Adresse sein"))
    }
}

/// Token für Konto `k`, gültig nur auf dem Server `aud` (leer = nur zum Erneuern/Verwalten).
fn token_fuer(z: &Zentrale, k: &Konto, aud: &str, t: i64) -> String {
    let i = Inhalt { sub: k.id, name: k.name.clone(), v: k.version, exp: t + token::LAUFZEIT, aud: aud.into() };
    token::ausstellen(&z.schluessel, &i)
}

/// `zugestimmt`: Der Datenschutzhinweis (`GET /datenschutz`) wurde bestätigt.
pub fn registrieren(
    z: &Zentrale,
    name: &str,
    email: &str,
    passwort: &str,
    zugestimmt: bool,
    server: &str,
    t: i64,
) -> Result<String, Nein> {
    let server = ziel(server)?;
    if !zugestimmt {
        return Err(nein(400, "Bitte den Datenschutzhinweis bestätigen (datenschutz: true)"));
    }
    name_pruefen(name)?;
    email_pruefen(email)?;
    passwort_pruefen(passwort)?;
    let hash = hashen(passwort);
    let c = db::sperre(&z.db);
    let id = db::anlegen(&c, name, email, &hash, t).map_err(|_| nein(500, "Datenbankfehler"))?;
    let id = id.ok_or_else(|| nein(409, "Name oder E-Mail schon vergeben"))?;
    db::protokollieren(&c, "konto", &format!("{name} registriert (#{id})"), t);
    db::angemeldet(&c, id, t).map_err(|_| nein(500, "Datenbankfehler"))?;
    let k = db::holen(&c, id).ok().flatten().ok_or_else(|| nein(500, "Datenbankfehler"))?;
    Ok(token_fuer(z, &k, &server, t))
}

/// Prüft Name/E-Mail und Passwort, ohne die Sperre zu beachten.
pub fn anmelden_ohne_sperre(z: &Zentrale, wer: &str, passwort: &str, t: i64) -> Result<Konto, Nein> {
    let gefunden = db::finden(&db::sperre(&z.db), wer).map_err(|_| nein(500, "Datenbankfehler"))?;
    // Hash immer prüfen, damit die Antwortzeit nicht verrät, ob es das Konto gibt.
    let (k, hash) = gefunden.unwrap_or_else(|| (Konto::leer(), z.attrappe.clone()));
    if k.id == 0 || !passt(passwort, &hash) {
        db::protokollieren(&db::sperre(&z.db), "fehlversuch", &format!("Anmeldung als „{wer}“ abgelehnt"), t);
        return Err(nein(401, "Name oder Passwort falsch"));
    }
    Ok(k)
}

/// Anmelden für den Server `server` (Adresse aus der Serverliste oder `nivo://join/<id>`);
/// das Token gilt nur dort.
pub fn anmelden(z: &Zentrale, wer: &str, passwort: &str, server: &str, t: i64) -> Result<String, Nein> {
    let server = ziel(server)?;
    let k = anmelden_ohne_sperre(z, wer, passwort, t)?;
    if let Some(s) = sperrtext(&k, t) {
        return Err(Nein(403, s));
    }
    db::angemeldet(&db::sperre(&z.db), k.id, t).map_err(|_| nein(500, "Datenbankfehler"))?;
    Ok(token_fuer(z, &k, &server, t))
}

/// Neues Token gegen ein noch gültiges, für denselben Server (der Zielserver lässt sich
/// nicht ändern, sonst könnte ein Server fremde Tokens umwidmen); scheitert nach Sperre.
pub fn erneuern(z: &Zentrale, alt: &str, t: i64) -> Result<String, Nein> {
    let i = token::pruefen(&z.schluessel.verifying_key(), alt, t).ok_or_else(|| nein(401, "Token ungültig"))?;
    let k = db::holen(&db::sperre(&z.db), i.sub).ok().flatten().ok_or_else(|| nein(401, "Token ungültig"))?;
    if k.version != i.v {
        return Err(nein(401, "Token ungültig"));
    }
    if let Some(s) = sperrtext(&k, t) {
        return Err(Nein(403, s));
    }
    Ok(token_fuer(z, &k, &i.aud, t))
}

impl Konto {
    fn leer() -> Konto {
        Konto {
            id: 0,
            name: String::new(),
            email: String::new(),
            erstellt: 0,
            zuletzt: 0,
            anmeldungen: 0,
            gesperrt_bis: 0,
            sperrgrund: String::new(),
            version: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ziele_fuer_tokens() {
        assert_eq!(ziel("").unwrap(), "");
        assert_eq!(ziel("wss://a.example.org").unwrap(), "wss://a.example.org");
        assert!(ziel("http://a.example.org").is_err());
        assert!(ziel("nivo://join/kaputt").is_err());
        let hex = "ab".repeat(32);
        let id = crate::vermittlung::id_normal(&hex).unwrap();
        assert_eq!(ziel(&format!("{JOIN}{hex}")).unwrap(), format!("{JOIN}{id}"), "Hex wird zu Base32");
        assert_eq!(ziel(&format!("{JOIN}{}", id.to_uppercase())).unwrap(), format!("{JOIN}{id}"));
    }
}
