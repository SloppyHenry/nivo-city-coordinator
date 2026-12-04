//! Signierte Anmelde-Tokens (Ed25519). Spielserver prüfen sie mit dem öffentlichen
//! Schlüssel von `GET /schluessel`, ohne beim Koordinator nachzufragen.
//! Form: `base64url(json).base64url(signatur)`, JSON: `{sub, name, v, exp}`.
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use base64::Engine;
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};

/// Laufzeit eines Tokens in Sekunden.
pub const LAUFZEIT: i64 = 3600;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Inhalt {
    pub sub: i64,
    pub name: String,
    /// Kontoversion: steigt bei Sperre und Passwortwechsel, alte Tokens gelten dann nicht mehr.
    pub v: i64,
    pub exp: i64,
}

/// Signierschlüssel aus der (verschlüsselten) Datenbank. Eine alte Schlüsseldatei
/// `alt` wird übernommen und gelöscht; ohne beides entsteht ein neuer Schlüssel.
pub fn schluessel_laden(c: &rusqlite::Connection, alt: &str) -> Result<SigningKey, String> {
    if let Some(b) = crate::db::geheimnis(c, "token") {
        let roh: [u8; 32] = b.try_into().map_err(|_| "Signierschlüssel kaputt".to_string())?;
        return Ok(SigningKey::from_bytes(&roh));
    }
    let k = match std::fs::read(alt) {
        Ok(b) => SigningKey::from_bytes(&b.try_into().map_err(|_| "Schlüsseldatei kaputt".to_string())?),
        Err(_) => SigningKey::generate(&mut rand::rngs::OsRng),
    };
    crate::db::geheimnis_setzen(c, "token", &k.to_bytes()).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(alt);
    Ok(k)
}

pub fn oeffentlich_b64(k: &SigningKey) -> String {
    B64.encode(k.verifying_key().to_bytes())
}

pub fn ausstellen(k: &SigningKey, i: &Inhalt) -> String {
    let json = serde_json::to_vec(i).expect("Token-Inhalt");
    let sig = k.sign(&json);
    format!("{}.{}", B64.encode(&json), B64.encode(sig.to_bytes()))
}

/// Prüft Signatur und Ablauf; die Kontoversion prüft der Aufrufer.
pub fn pruefen(k: &VerifyingKey, token: &str, jetzt: i64) -> Option<Inhalt> {
    let (a, b) = token.split_once('.')?;
    let json = B64.decode(a).ok()?;
    let sig: [u8; 64] = B64.decode(b).ok()?.try_into().ok()?;
    k.verify(&json, &Signature::from_bytes(&sig)).ok()?;
    let i: Inhalt = serde_json::from_slice(&json).ok()?;
    (i.exp > jetzt).then_some(i)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn echt_falsch_und_abgelaufen() {
        let k = SigningKey::generate(&mut rand::rngs::OsRng);
        let i = Inhalt { sub: 7, name: "nova".into(), v: 0, exp: 100 };
        let t = ausstellen(&k, &i);
        assert_eq!(pruefen(&k.verifying_key(), &t, 50), Some(i));
        assert_eq!(pruefen(&k.verifying_key(), &t, 100), None, "abgelaufen");
        let fremd = SigningKey::generate(&mut rand::rngs::OsRng);
        assert_eq!(pruefen(&fremd.verifying_key(), &t, 50), None, "fremder Schlüssel");
        let mut kaputt = t.clone();
        kaputt.replace_range(0..1, if t.starts_with('e') { "f" } else { "e" });
        assert_eq!(pruefen(&k.verifying_key(), &kaputt, 50), None, "verändert");
    }
}
