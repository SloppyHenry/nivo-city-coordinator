//! Zustand und Tastenbedienung des Dashboards.
use crate::daten::Quelle;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use serde_json::Value;

#[derive(Clone, Copy, PartialEq)]
pub enum Reiter {
    Uebersicht,
    Server,
    Ids,
    Spieler,
    Protokoll,
}

pub const REITER: [(Reiter, &str); 5] = [
    (Reiter::Uebersicht, "1 Übersicht"),
    (Reiter::Server, "2 Server"),
    (Reiter::Ids, "3 Server-IDs"),
    (Reiter::Spieler, "4 Spieler"),
    (Reiter::Protokoll, "5 Protokoll"),
];

/// Was eine Eingabezeile gerade abfragt.
#[derive(Clone, PartialEq)]
pub enum Frage {
    Suche,
    SperrTage(i64),
    SperrGrund(i64, i64),
    ServerGrund(String),
    /// Neueste Version veröffentlichen, dann den Hinweis dazu.
    Version,
    VersionHinweis(String),
    /// Konto löschen: Name zur Bestätigung eintippen.
    Loeschen(i64, String),
}

pub struct Zustand {
    pub quelle: Quelle,
    pub reiter: Reiter,
    pub status: Value,
    pub konten: Vec<Value>,
    pub protokoll: Vec<Value>,
    pub suche: String,
    pub auswahl: usize,
    pub frage: Option<Frage>,
    pub eingabe: String,
    pub meldung: String,
    pub ende: bool,
}

impl Zustand {
    pub fn neu(quelle: Quelle) -> Zustand {
        Zustand {
            quelle,
            reiter: Reiter::Uebersicht,
            status: Value::Null,
            konten: Vec::new(),
            protokoll: Vec::new(),
            suche: String::new(),
            auswahl: 0,
            frage: None,
            eingabe: String::new(),
            meldung: String::new(),
            ende: false,
        }
    }

    pub fn aktualisieren(&mut self) {
        let r = (|| -> Result<(), String> {
            self.status = self.quelle.status()?;
            self.konten = self.quelle.konten(&self.suche)?;
            self.protokoll = self.quelle.protokoll()?;
            Ok(())
        })();
        if let Err(e) = r {
            self.meldung = format!("Koordinator nicht erreichbar ({}): {e}", self.quelle.basis());
        }
        self.auswahl = self.auswahl.min(self.zeilen().saturating_sub(1));
    }

    /// Server-Zeilen: erst aktive, dann gesperrte (Adresse, gesperrt?).
    pub fn server_zeilen(&self) -> Vec<(String, bool)> {
        let aktiv = self.status["server"].as_array().into_iter().flatten();
        let gesperrt = self.status["gesperrte_server"].as_array().into_iter().flatten();
        aktiv
            .map(|s| (s["adresse"].as_str().unwrap_or("").to_string(), false))
            .chain(gesperrt.map(|s| (s[0].as_str().unwrap_or("").to_string(), true)))
            .collect()
    }

    /// Server-ID-Zeilen: erst angemeldete, dann gesperrte IDs (ID, gesperrt?).
    pub fn id_zeilen(&self) -> Vec<(String, bool)> {
        let online = self.status["server_ids"].as_array().into_iter().flatten();
        let gesperrt = self.status["gesperrte_server"].as_array().into_iter().flatten();
        online
            .map(|s| (s["id"].as_str().unwrap_or("").to_string(), false))
            .chain(gesperrt.filter_map(|s| s[0].as_str()).filter(|a| !a.contains("://")).map(|a| (a.to_string(), true)))
            .collect()
    }

    fn auswahl_zeile(&self) -> Option<(String, bool)> {
        match self.reiter {
            Reiter::Server => self.server_zeilen().get(self.auswahl).cloned(),
            Reiter::Ids => self.id_zeilen().get(self.auswahl).cloned(),
            _ => None,
        }
    }

    fn zeilen(&self) -> usize {
        match self.reiter {
            Reiter::Server => self.server_zeilen().len(),
            Reiter::Ids => self.id_zeilen().len(),
            Reiter::Spieler => self.konten.len(),
            Reiter::Protokoll => self.protokoll.len(),
            Reiter::Uebersicht => 0,
        }
    }

    pub fn taste(&mut self, k: KeyEvent) {
        if self.frage.is_some() {
            return self.eingabe_taste(k.code);
        }
        match k.code {
            KeyCode::Char('q') | KeyCode::Esc => self.ende = true,
            KeyCode::Char(c @ '1'..='5') => self.wechseln(REITER[(c as usize) - ('1' as usize)].0),
            KeyCode::Tab => {
                let i = REITER.iter().position(|r| r.0 == self.reiter).unwrap_or(0) + 1;
                self.wechseln(REITER[i % REITER.len()].0)
            }
            KeyCode::Up => self.auswahl = self.auswahl.saturating_sub(1),
            KeyCode::Down => self.auswahl = (self.auswahl + 1).min(self.zeilen().saturating_sub(1)),
            KeyCode::PageUp => self.auswahl = self.auswahl.saturating_sub(15),
            KeyCode::PageDown => self.auswahl = (self.auswahl + 15).min(self.zeilen().saturating_sub(1)),
            KeyCode::Char('r') => self.aktualisieren(),
            KeyCode::Char('/') | KeyCode::Char('s') if self.reiter == Reiter::Spieler => {
                self.fragen(Frage::Suche, &self.suche.clone())
            }
            KeyCode::Char('b') => self.sperre_beginnen(),
            KeyCode::Char('u') => self.entsperren(),
            KeyCode::Char('x') if self.reiter == Reiter::Spieler => self.loeschen_beginnen(),
            KeyCode::Char('m') if self.reiter == Reiter::Spieler => self.reset_mail(),
            KeyCode::Char('v') if self.reiter == Reiter::Server => {
                let alt = self.status["neueste_version"].as_str().unwrap_or("").to_string();
                self.fragen(Frage::Version, &alt)
            }
            _ => {}
        }
    }

    fn wechseln(&mut self, r: Reiter) {
        self.reiter = r;
        self.auswahl = 0;
    }

    fn fragen(&mut self, f: Frage, vorgabe: &str) {
        self.frage = Some(f);
        self.eingabe = vorgabe.to_string();
    }

    fn eingabe_taste(&mut self, k: KeyCode) {
        match k {
            KeyCode::Esc => self.frage = None,
            KeyCode::Enter => self.bestaetigen(),
            KeyCode::Backspace => {
                self.eingabe.pop();
            }
            KeyCode::Char(c) if self.eingabe.chars().count() < 200 => self.eingabe.push(c),
            _ => {}
        }
    }

    fn sperre_beginnen(&mut self) {
        match self.reiter {
            Reiter::Spieler => {
                if let Some(id) = self.konten.get(self.auswahl).and_then(|k| k["id"].as_i64()) {
                    self.fragen(Frage::SperrTage(id), "0");
                }
            }
            Reiter::Server | Reiter::Ids => {
                if let Some((a, false)) = self.auswahl_zeile() {
                    self.fragen(Frage::ServerGrund(a), "");
                }
            }
            _ => {}
        }
    }

    fn bestaetigen(&mut self) {
        let text = self.eingabe.trim().to_string();
        let ergebnis = match self.frage.take() {
            Some(Frage::Suche) => {
                self.suche = text;
                self.auswahl = 0;
                Ok(())
            }
            Some(Frage::SperrTage(id)) => match text.parse::<i64>() {
                Ok(t) if t >= 0 => {
                    self.fragen(Frage::SperrGrund(id, t), "");
                    return;
                }
                _ => Err("Dauer: ganze Zahl in Tagen, 0 = dauerhaft".to_string()),
            },
            Some(Frage::SperrGrund(id, tage)) => self.quelle.konto_sperren(id, tage, &text).map(|_| ()),
            Some(Frage::ServerGrund(a)) => self.quelle.server_sperren(&a, &text).map(|_| ()),
            Some(Frage::Version) => {
                let alt = self.status["hinweis"].as_str().unwrap_or("").to_string();
                self.fragen(Frage::VersionHinweis(text), &alt);
                return;
            }
            Some(Frage::VersionHinweis(v)) => self.quelle.version_setzen(&v, &text).map(|_| ()),
            Some(Frage::Loeschen(id, name)) if text == name => self.quelle.konto_loeschen(id).map(|_| ()),
            Some(Frage::Loeschen(..)) => Err("Name stimmt nicht, nichts gelöscht".to_string()),
            None => Ok(()),
        };
        self.meldung = match ergebnis {
            Ok(()) => "Erledigt.".into(),
            Err(e) => format!("Fehler: {e}"),
        };
        self.aktualisieren();
    }

    fn loeschen_beginnen(&mut self) {
        let k = self.konten.get(self.auswahl);
        if let (Some(id), Some(name)) = (k.and_then(|k| k["id"].as_i64()), k.and_then(|k| k["name"].as_str())) {
            self.fragen(Frage::Loeschen(id, name.to_string()), "");
        }
    }

    /// Code zum Zurücksetzen an die E-Mail des gewählten Kontos.
    fn reset_mail(&mut self) {
        let Some(id) = self.konten.get(self.auswahl).and_then(|k| k["id"].as_i64()) else { return };
        self.meldung = match self.quelle.konto_zuruecksetzen(id) {
            Ok(v) => v["text"].as_str().unwrap_or("Mail ist unterwegs.").to_string(),
            Err(e) => format!("Fehler: {e}"),
        };
    }

    fn entsperren(&mut self) {
        let r = match self.reiter {
            Reiter::Spieler => match self.konten.get(self.auswahl).and_then(|k| k["id"].as_i64()) {
                Some(id) => self.quelle.konto_entsperren(id),
                None => return,
            },
            Reiter::Server | Reiter::Ids => match self.auswahl_zeile() {
                Some((a, true)) => self.quelle.server_entsperren(&a),
                _ => return,
            },
            _ => return,
        };
        self.meldung = r.map_or_else(|e| format!("Fehler: {e}"), |_| "Entsperrt.".into());
        self.aktualisieren();
    }
}
