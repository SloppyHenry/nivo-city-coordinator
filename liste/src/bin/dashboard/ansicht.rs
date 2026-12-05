//! Zeichnet das Dashboard (ratatui).
use crate::daten::{alter, datum};
use crate::zustand::{Frage, Reiter, Zustand, REITER};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Cell, Paragraph, Row, Sparkline, Table, TableState, Tabs};
use ratatui::Frame;
use serde_json::Value;

pub const NEON: Color = Color::Rgb(255, 60, 200);
pub const CYAN: Color = Color::Rgb(0, 230, 255);
pub const ROT: Color = Color::Rgb(255, 80, 80);

pub fn s(v: &Value, k: &str) -> String {
    match &v[k] {
        Value::String(t) => t.clone(),
        Value::Null => String::new(),
        x => x.to_string(),
    }
}

pub fn n(v: &Value, k: &str) -> i64 {
    v[k].as_i64().unwrap_or(0)
}

pub fn zeichnen(f: &mut Frame, z: &Zustand) {
    let [kopf, reiter, inhalt, fuss] =
        Layout::vertical([Constraint::Length(1), Constraint::Length(1), Constraint::Min(5), Constraint::Length(2)])
            .areas(f.area());
    let jetzt = n(&z.status, "jetzt");
    let titel = format!(
        " NIVO CITY KOORDINATOR   {} UTC   läuft {}",
        datum(jetzt),
        alter(jetzt, n(&z.status, "laeuft_seit")).replace("vor ", "seit ")
    );
    f.render_widget(Paragraph::new(titel).style(Style::new().fg(Color::Black).bg(NEON).bold()), kopf);
    let pos = REITER.iter().position(|r| r.0 == z.reiter).unwrap_or(0);
    f.render_widget(
        Tabs::new(REITER.iter().map(|r| r.1)).select(pos).highlight_style(Style::new().fg(CYAN).bold()),
        reiter,
    );
    match z.reiter {
        Reiter::Uebersicht => uebersicht(f, inhalt, z),
        Reiter::Server => server(f, inhalt, z),
        Reiter::Ids => crate::ids::ids(f, inhalt, z),
        Reiter::Spieler => spieler(f, inhalt, z),
        Reiter::Protokoll => protokoll(f, inhalt, z, z.protokoll.len()),
    }
    fusszeile(f, fuss, z);
}

fn kachel(f: &mut Frame, r: Rect, titel: &str, wert: i64, farbe: Color) {
    let p = Paragraph::new(Line::from(Span::styled(wert.to_string(), Style::new().fg(farbe).bold()))).centered();
    f.render_widget(p.block(Block::bordered().title(titel.to_string())), r);
}

fn uebersicht(f: &mut Frame, r: Rect, z: &Zustand) {
    let [kacheln, kurve1, kurve2, unten] =
        Layout::vertical([Constraint::Length(3), Constraint::Length(6), Constraint::Length(6), Constraint::Min(3)])
            .areas(r);
    let st = &z.status;
    let werte = [
        ("Server aktiv", st["server"].as_array().map_or(0, |a| a.len() as i64), CYAN),
        ("Server mit ID", st["server_ids"].as_array().map_or(0, |a| a.len() as i64), CYAN),
        ("Spieler online", n(st, "spieler_online"), CYAN),
        ("Konten", n(st, "konten"), NEON),
        ("neu (24 h)", n(st, "neu_24h"), NEON),
        ("aktiv (24 h)", n(st, "aktiv_24h"), NEON),
        ("gesperrt", n(st, "gesperrt"), ROT),
        ("Fehlanmeldungen 24 h", n(st, "fehlversuche_24h"), ROT),
    ];
    let felder = Layout::horizontal(werte.iter().map(|_| Constraint::Ratio(1, werte.len() as u32))).split(kacheln);
    for (i, (t, w, c)) in werte.iter().enumerate() {
        kachel(f, felder[i], t, *w, *c);
    }
    let verlauf: Vec<&Value> = st["verlauf"].as_array().map(|a| a.iter().collect()).unwrap_or_default();
    kurve(f, kurve1, &verlauf, 2, "Spieler online, letzte 24 h", CYAN);
    kurve(f, kurve2, &verlauf, 1, "Server aktiv, letzte 24 h", NEON);
    protokoll(f, unten, z, 50);
}

/// Verlauf auf die Breite verdichten (Höchstwert je Abschnitt).
fn kurve(f: &mut Frame, r: Rect, punkte: &[&Value], spalte: usize, titel: &str, farbe: Color) {
    let breite = r.width.saturating_sub(2).max(1) as usize;
    let werte: Vec<u64> = punkte.iter().map(|p| p[spalte].as_u64().unwrap_or(0)).collect();
    let je = werte.len().div_ceil(breite).max(1);
    let daten: Vec<u64> = werte.chunks(je).map(|c| c.iter().copied().max().unwrap_or(0)).collect();
    let hoch = daten.iter().copied().max().unwrap_or(0);
    let block = Block::bordered().title(format!("{titel} (Spitze {hoch})"));
    f.render_widget(Sparkline::default().data(&daten).style(Style::new().fg(farbe)).block(block), r);
}

pub fn tabelle<'a>(
    f: &mut Frame,
    r: Rect,
    titel: String,
    kopf: &[&'a str],
    zeilen: Vec<Row<'a>>,
    breiten: &[Constraint],
    auswahl: usize,
) {
    let t = Table::new(zeilen, breiten.to_vec())
        .header(Row::new(kopf.to_vec()).style(Style::new().fg(CYAN).add_modifier(Modifier::BOLD)))
        .row_highlight_style(Style::new().bg(Color::Rgb(60, 20, 70)).bold())
        .block(Block::bordered().title(titel));
    f.render_stateful_widget(t, r, &mut TableState::default().with_selected(Some(auswahl)));
}

fn server(f: &mut Frame, r: Rect, z: &Zustand) {
    let jetzt = n(&z.status, "jetzt");
    let aktiv = z.status["server"].as_array().cloned().unwrap_or_default();
    let mut zeilen: Vec<Row> = aktiv
        .iter()
        .map(|e| {
            Row::new(vec![
                s(e, "name"),
                format!("{}/{}", n(e, "spieler"), n(e, "max")),
                s(e, "adresse"),
                s(e, "karte"),
                s(e, "version"),
                if e["passwort"].as_bool() == Some(true) { "ja".into() } else { "".into() },
                alter(jetzt, n(e, "gesehen")),
            ])
        })
        .collect();
    for g in z.status["gesperrte_server"].as_array().into_iter().flatten() {
        let grund = g[1].as_str().unwrap_or("").to_string();
        zeilen.push(Row::new(vec![
            Cell::from("GESPERRT").red(),
            "".into(),
            g[0].as_str().unwrap_or("").to_string().into(),
            grund.into(),
        ]));
    }
    let breiten = [
        Constraint::Length(24),
        Constraint::Length(7),
        Constraint::Min(24),
        Constraint::Length(12),
        Constraint::Length(8),
        Constraint::Length(4),
        Constraint::Length(10),
    ];
    let kopf = ["Name", "Spieler", "Adresse", "Karte", "Version", "PW", "Meldung"];
    let titel = format!(" {} Server aktiv · {} ", aktiv.len(), versionen(&aktiv, &s(&z.status, "neueste_version")));
    tabelle(f, r, titel, &kopf, zeilen, &breiten, z.auswahl);
}

/// Bytes lesbar: „12,3 MB“.
pub fn bytes(b: i64) -> String {
    let b = b.max(0) as f64;
    let (wert, einheit) = match b {
        x if x >= 1e9 => (x / 1e9, "GB"),
        x if x >= 1e6 => (x / 1e6, "MB"),
        x if x >= 1e3 => (x / 1e3, "kB"),
        x => (x, "B"),
    };
    format!("{wert:.1} {einheit}").replace('.', ",")
}

fn spieler(f: &mut Frame, r: Rect, z: &Zustand) {
    let jetzt = n(&z.status, "jetzt");
    let zeilen: Vec<Row> = z
        .konten
        .iter()
        .map(|k| {
            let gesperrt = n(k, "gesperrt_bis") > jetzt;
            let status = if gesperrt {
                Cell::from(format!("gesperrt bis {}: {}", datum(n(k, "gesperrt_bis")), s(k, "sperrgrund"))).fg(ROT)
            } else {
                Cell::from("ok").fg(CYAN)
            };
            Row::new(vec![
                Cell::from(format!("#{}", n(k, "id"))),
                s(k, "name").into(),
                s(k, "email").into(),
                datum(n(k, "erstellt")).into(),
                alter(jetzt, n(k, "zuletzt")).into(),
                n(k, "anmeldungen").to_string().into(),
                status,
            ])
        })
        .collect();
    let breiten = [
        Constraint::Length(6),
        Constraint::Length(20),
        Constraint::Length(28),
        Constraint::Length(17),
        Constraint::Length(10),
        Constraint::Length(6),
        Constraint::Min(20),
    ];
    let kopf = ["ID", "Name", "E-Mail", "Registriert", "Zuletzt", "Anm.", "Status"];
    let suche = if z.suche.is_empty() { "alle".to_string() } else { format!("Suche „{}“", z.suche) };
    tabelle(f, r, format!(" Konten: {} ({}) ", z.konten.len(), suche), &kopf, zeilen, &breiten, z.auswahl);
}

fn protokoll(f: &mut Frame, r: Rect, z: &Zustand, max: usize) {
    let zeilen: Vec<Row> = z
        .protokoll
        .iter()
        .take(max)
        .map(|p| {
            let art = s(p, "art");
            let farbe = match art.as_str() {
                "sperre" | "fehlversuch" | "server" => ROT,
                _ => CYAN,
            };
            Row::new(vec![Cell::from(datum(n(p, "zeit"))), Cell::from(art).fg(farbe), Cell::from(s(p, "text"))])
        })
        .collect();
    let breiten = [Constraint::Length(17), Constraint::Length(12), Constraint::Min(20)];
    let auswahl = if z.reiter == Reiter::Protokoll { z.auswahl } else { usize::MAX };
    tabelle(f, r, " Protokoll ".into(), &["Zeit (UTC)", "Art", "Ereignis"], zeilen, &breiten, auswahl);
}

fn fusszeile(f: &mut Frame, r: Rect, z: &Zustand) {
    let hilfe = match (&z.frage, z.reiter) {
        (Some(fr), _) => {
            let frage = match fr {
                Frage::Suche => "Suche nach Name oder E-Mail".to_string(),
                Frage::SperrTage(id) => format!("Konto #{id} sperren: Dauer in Tagen (0 = dauerhaft)"),
                Frage::SperrGrund(id, _) => format!("Konto #{id} sperren: Grund"),
                Frage::ServerGrund(a) => format!("Server {a} sperren: Grund"),
                Frage::Version => "Neueste Version veröffentlichen (leer = keine)".to_string(),
                Frage::VersionHinweis(v) => format!("Hinweis an die Server zu Version {v}"),
                Frage::Loeschen(id, name) => {
                    format!("Konto #{id} ENDGÜLTIG löschen: zur Bestätigung „{name}“ eintippen")
                }
            };
            format!("{frage}: {}▌   (Enter bestätigen, Esc abbrechen)", z.eingabe)
        }
        (None, Reiter::Spieler) => {
            "↑↓ wählen  / suchen  b sperren  u entsperren  m Reset-Mail  x löschen  r neu laden  Tab/1-5 Reiter  q Ende"
                .into()
        }
        (None, Reiter::Ids) => {
            "↑↓ wählen  b Server-ID sperren  u entsperren  r neu laden  Tab/1-5 Reiter  q Ende".into()
        }
        (None, Reiter::Server) => {
            "↑↓ wählen  b Server sperren  u entsperren  v Version veröffentlichen  r neu laden  Tab/1-5 Reiter  q Ende"
                .into()
        }
        _ => "Tab/1-5 Reiter  r neu laden  q Ende   (aktualisiert alle 3 s)".into(),
    };
    let zeilen = vec![Line::from(z.meldung.clone()).fg(NEON), Line::from(hilfe).fg(Color::Gray)];
    f.render_widget(Paragraph::new(zeilen), r);
}

/// „Versionen 0.1.0×3, 0.0.9×1 · veröffentlicht 0.1.0“
fn versionen(aktiv: &[Value], neueste: &str) -> String {
    let mut zaehler: std::collections::BTreeMap<String, usize> = Default::default();
    for e in aktiv {
        *zaehler.entry(s(e, "version")).or_default() += 1;
    }
    let liste: Vec<String> =
        zaehler.iter().rev().map(|(v, n)| format!("{}×{n}", if v.is_empty() { "?" } else { v })).collect();
    let neu = if neueste.is_empty() { "keine".into() } else { neueste.to_string() };
    format!("Versionen {} · veröffentlicht {neu} ", if liste.is_empty() { "–".into() } else { liste.join(", ") })
}

#[cfg(test)]
mod tests {
    #[test]
    fn bytes_lesbar() {
        assert_eq!(super::bytes(512), "512,0 B");
        assert_eq!(super::bytes(12_300_000), "12,3 MB");
    }
}
