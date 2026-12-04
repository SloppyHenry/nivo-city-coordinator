use super::*;
use crate::konten;
use crate::zentrale::App;

fn app() -> (App, tempfile::TempDir) {
    let o = tempfile::tempdir().unwrap();
    let a = crate::zentrale::Zentrale::oeffnen_mit(o.path().to_str().unwrap(), "").unwrap();
    konten::registrieren(&a, "anna", "anna@example.org", "altes-passwort", true, "", 0).unwrap();
    konten::registrieren(&a, "ohnemail", "", "altes-passwort", true, "", 0).unwrap();
    (a, o)
}

#[test]
fn code_setzt_passwort_und_macht_tokens_ungueltig() {
    let (a, _o) = app();
    let token = konten::anmelden(&a, "anna", "altes-passwort", "", 10).unwrap();
    let (k, code) = vergessen(&a, "anna@example.org", 100).expect("Code für Konto mit E-Mail");
    assert_eq!(k.name, "anna");
    assert_eq!(zuruecksetzen(&a, "anna", &code, "kurz", 110), Err(Nein(400, "Passwort: 8 bis 200 Zeichen".into())));
    zuruecksetzen(&a, "anna", &code.to_lowercase(), "neues-passwort", 120).unwrap();
    assert!(konten::anmelden(&a, "anna", "altes-passwort", "", 130).is_err());
    assert!(konten::anmelden(&a, "anna", "neues-passwort", "", 130).is_ok());
    assert!(konten::erneuern(&a, &token, 130).is_err(), "altes Token verfällt");
    assert!(zuruecksetzen(&a, "anna", &code, "noch-ein-passwort", 140).is_err(), "Code nur einmal");
}

#[test]
fn kein_code_ohne_email_ohne_konto_oder_zu_schnell() {
    let (a, _o) = app();
    assert!(vergessen(&a, "ohnemail", 100).is_none());
    assert!(vergessen(&a, "niemand", 100).is_none());
    assert!(vergessen(&a, "anna", 100).is_some());
    assert!(vergessen(&a, "anna", 100 + ABSTAND - 1).is_none(), "Abstand zwischen zwei Mails");
    assert!(vergessen(&a, "anna", 100 + ABSTAND).is_some());
}

#[test]
fn ablauf_und_fehlversuche() {
    let (a, _o) = app();
    let (_, code) = vergessen(&a, "anna", 100).unwrap();
    assert!(zuruecksetzen(&a, "anna", &code, "neues-passwort", 100 + GILT).is_err(), "abgelaufen");
    let (_, code) = vergessen(&a, "anna", 200 + GILT).unwrap();
    for _ in 0..VERSUCHE {
        assert!(zuruecksetzen(&a, "anna", "XXXX-XXXX", "neues-passwort", 210 + GILT).is_err());
    }
    assert!(zuruecksetzen(&a, "anna", &code, "neues-passwort", 220 + GILT).is_err(), "nach 5 Fehlversuchen gesperrt");
    assert!(zuruecksetzen(&a, "niemand", &code, "neues-passwort", 220 + GILT).is_err());
}
