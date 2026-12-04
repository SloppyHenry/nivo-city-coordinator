//! Reiter „Server-IDs“ (RELAY.md): Code, online, direkt/Relay, Relay-Bytes, Sperren.
use crate::ansicht::{bytes, n, s, tabelle, CYAN};
use crate::daten::alter;
use crate::zustand::Zustand;
use ratatui::layout::{Constraint, Rect};
use ratatui::style::Stylize;
use ratatui::widgets::{Cell, Row};
use ratatui::Frame;

/// Server mit ID (RELAY.md): Code, online, direkt/Relay, Relay-Bytes; gesperrte IDs darunter.
pub fn ids(f: &mut Frame, r: Rect, z: &Zustand) {
    let jetzt = n(&z.status, "jetzt");
    let online = z.status["server_ids"].as_array().cloned().unwrap_or_default();
    let (mut direkt, mut relay) = (0, 0);
    let mut zeilen: Vec<Row> = online
        .iter()
        .map(|e| {
            let (d, rl) = (n(e, "direkt"), n(e, "ueber_relay"));
            direkt += d;
            relay += rl;
            let anteil = if d + rl > 0 { format!("{d}/{rl} ({}% Relay)", rl * 100 / (d + rl)) } else { "–".into() };
            Row::new(vec![
                Cell::from(s(e, "name")),
                Cell::from(s(e, "id").chars().take(12).collect::<String>() + "…"),
                Cell::from(s(e, "code")),
                Cell::from("online").fg(CYAN),
                Cell::from(format!("{}/{}", n(e, "spieler"), n(e, "max"))),
                Cell::from(anteil),
                Cell::from(bytes(n(e, "relay_bytes"))),
                Cell::from(if e["oeffentlich"].as_bool() == Some(true) { "ja" } else { "" }),
                Cell::from(if e["passwort"].as_bool() == Some(true) { "ja" } else { "" }),
                Cell::from(alter(jetzt, n(e, "gesehen"))),
            ])
        })
        .collect();
    for g in z.status["gesperrte_server"].as_array().into_iter().flatten() {
        let id = g[0].as_str().unwrap_or("");
        if id.contains("://") {
            continue;
        }
        zeilen.push(Row::new(vec![
            Cell::from("GESPERRT").red(),
            Cell::from(id.chars().take(12).collect::<String>() + "…"),
            Cell::from(g[1].as_str().unwrap_or("").to_string()),
        ]));
    }
    let breiten = [
        Constraint::Length(20),
        Constraint::Length(14),
        Constraint::Length(15),
        Constraint::Length(7),
        Constraint::Length(7),
        Constraint::Length(20),
        Constraint::Length(10),
        Constraint::Length(5),
        Constraint::Length(4),
        Constraint::Min(8),
    ];
    let kopf = ["Name", "ID", "Code", "Status", "Spieler", "direkt/Relay", "Relay-Bytes", "Öff.", "PW", "Meldung"];
    let gesamt = direkt + relay;
    let quote = if gesamt > 0 { format!("{}% direkt", direkt * 100 / gesamt) } else { "keine Verbindungen".into() };
    let titel = format!(" {} Server mit ID online · {direkt} direkt, {relay} Relay · {quote} ", online.len());
    tabelle(f, r, titel, &kopf, zeilen, &breiten, z.auswahl);
}
