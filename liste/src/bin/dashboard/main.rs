//! Terminal-Dashboard des Koordinators: Server, Spieler, Sperren, Protokoll.
//! Start auf dem Server: `nivo-city-dashboard` (spricht mit `NPL_ADMIN_URL`,
//! Standard http://127.0.0.1:24571, also aus dem Container heraus).
mod ansicht;
mod daten;
mod ids;
mod zustand;

use ratatui::crossterm::event::{self, Event, KeyEventKind};
use std::time::{Duration, Instant};

fn main() -> std::io::Result<()> {
    let mut z = zustand::Zustand::neu(daten::Quelle::neu());
    z.aktualisieren();
    let mut term = ratatui::init();
    let mut zuletzt = Instant::now();
    let ergebnis = loop {
        if let Err(e) = term.draw(|f| ansicht::zeichnen(f, &z)) {
            break Err(e);
        }
        if event::poll(Duration::from_millis(250))? {
            if let Event::Key(k) = event::read()? {
                if k.kind == KeyEventKind::Press {
                    z.taste(k);
                }
            }
        }
        if z.ende {
            break Ok(());
        }
        if zuletzt.elapsed() >= Duration::from_secs(3) && z.frage.is_none() {
            z.aktualisieren();
            zuletzt = Instant::now();
        }
    };
    ratatui::restore();
    ergebnis
}
