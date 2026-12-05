//! Tests der Vermittlung (`vermittlung.rs`).
use super::*;
use ed25519_dalek::{Signer, SigningKey};

fn schluessel() -> (SigningKey, String) {
    let k = SigningKey::from_bytes(&[7u8; 32]);
    let id = id_normal(&hex::encode(k.verifying_key().as_bytes())).unwrap();
    (k, id)
}

fn signiert(v: &mut Vermittlung, k: &SigningKey, id: &str, zweck: &str) -> Value {
    let n = v.herausforderung(0).unwrap();
    let s = k.sign(signiertext(zweck, &n, id).as_bytes());
    json!({"id": id, "nonce": n, "signatur": hex::encode(s.to_bytes()), "name": "Nacht", "oeffentlich": true,
           "adressen": ["1.2.3.4:5000", "kaputt"], "relay": "https://relay.nivo-game.de/", "passwort": true})
}

#[test]
fn id_formen() {
    let (_, id) = schluessel();
    assert_eq!(id.len(), 52);
    assert_eq!(id_normal(&id.to_uppercase()), Some(id.clone()));
    assert!(id_normal("abc").is_none());
}

#[test]
fn codes() {
    assert_eq!(code_normal("nivo-7k3q-m9xa").as_deref(), Some("NIVO-7K3Q-M9XA"));
    assert_eq!(code_normal(" 7K3Q M9XA ").as_deref(), Some("NIVO-7K3Q-M9XA"));
    assert_eq!(code_normal("nivo://join/NIVO-7K3Q-M9XA").as_deref(), Some("NIVO-7K3Q-M9XA"));
    assert!(code_normal("NIVO-0000-1111").is_none(), "0 und 1 gibt es nicht");
    assert!(code_normal(&neuer_code()).is_some());
}

#[test]
fn anmelden_und_aufloesen() {
    let mut v = Vermittlung::default();
    let (k, id) = schluessel();
    let m = signiert(&mut v, &k, &id, "anmelden");
    assert_eq!(v.pruefen(&m, "anmelden", 1).unwrap(), id);
    assert_eq!(v.pruefen(&m, "anmelden", 1).unwrap_err().0, 401, "Herausforderung verbraucht");
    let a = v.anmelden(&id, &m, &HashSet::new(), 1).unwrap();
    assert_eq!(a.adressen, vec!["1.2.3.4:5000".to_string()]);
    let r = v.aufloesen(&a.code.to_lowercase(), &HashSet::new(), "https://x", 2).unwrap();
    assert_eq!(r["id"], json!(id));
    assert_eq!(r["online"], json!(true));
    assert_eq!(r["passwort"], json!(true));
    assert_eq!(v.oeffentliche(2)[0].adresse, format!("nivo://join/{id}"));
    let r = v.aufloesen(&format!("nivo://join/{id}"), &HashSet::new(), "https://x", 2 + ONLINE).unwrap();
    assert_eq!(r["online"], json!(false), "ohne Erneuerung offline");
    assert_eq!(r["code"], json!(a.code), "Code bleibt");
    let gesperrt: HashSet<String> = [id.clone()].into();
    assert!(v.aufloesen(&a.code, &gesperrt, "", 3).is_none());
    assert_eq!(v.anmelden(&id, &m, &gesperrt, 3).unwrap_err().0, 403);
}

#[test]
fn falsche_signatur_und_abgelaufen() {
    let mut v = Vermittlung::default();
    let (k, id) = schluessel();
    let mut m = signiert(&mut v, &k, &id, "anmelden");
    assert_eq!(v.pruefen(&m, "abmelden", 1).unwrap_err().0, 401, "anderer Zweck");
    let m2 = signiert(&mut v, &k, &id, "anmelden");
    assert_eq!(v.pruefen(&m2, "anmelden", HERAUSFORDERUNG_GILT + 1).unwrap_err().0, 401);
    m["id"] = json!(id_normal(&hex::encode([9u8; 32])).unwrap());
    assert_eq!(v.pruefen(&m, "anmelden", 1).unwrap_err().0, 401);
}

#[test]
fn code_neu_wuerfeln() {
    let mut v = Vermittlung::default();
    let (alt, neu) = (v.code_fuer("a", false).0, v.code_fuer("a", true).0);
    assert_ne!(alt, neu);
    assert!(v.aufloesen(&alt, &HashSet::new(), "", 0).is_none(), "alter Code ungültig");
    assert_eq!(v.code_fuer("a", false), (neu, false));
}

#[test]
fn bremse() {
    let mut v = Vermittlung::default();
    for _ in 0..AUFLOESEN_MINUTE {
        assert!(v.darf("1.2.3.4", AUFLOESEN_MINUTE, 60, 0));
    }
    assert!(!v.darf("1.2.3.4", AUFLOESEN_MINUTE, 60, 59));
    assert!(v.darf("1.2.3.4", AUFLOESEN_MINUTE, 60, 60));
}
