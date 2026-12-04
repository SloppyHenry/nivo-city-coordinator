# Nivo City Coordinator

Zentrale Dienste für Nivo City (Rust): öffentliche Serverliste, zentrale Konten mit signierten Ed25519-Tokens, globale Sperren und ein Terminal-Dashboard.

- Prüfen: `./tools/check.sh`
- Schnittstelle: `liste/src/api.rs` (öffentlich), `liste/src/admin.rs` (nur 127.0.0.1, für das Dashboard)
- Docker: `deploy/`, Doku: `docs/SERVERLISTE.md`, `docs/ANMELDUNG.md`

## Installation auf einem Linux-Server

Docker Compose mit systemd-Dienst `nivo-city-coordinator` (Port 24570):

```bash
sudo deploy/install.sh [--port 24570]
```

Dashboard auf dem Server: `nivo-city-dashboard` (bzw. `ssh -t <server> nivo-city-dashboard`); Tasten 1–4 Reiter, `/` Spieler suchen, `b` sperren, `u` entsperren, `q` Ende.
Daten (Konten-Datenbank, Signierschlüssel) liegen im Host-Ordner `/nivo-city-coordinator/daten` (Bind-Mount, uid 10001; `NPL_DATENORDNER`). Sicherung: `deploy/sichern.sh` (täglich per cron, behält 14 Stände).
Datenschutz: Hinweis unter `GET /datenschutz` (Text in `deploy/datenschutz.txt` oder Datei aus `NPL_DATENSCHUTZ`), Auskunft und Löschen per `POST /konto/auskunft` und `/konto/loeschen`.

Entfernen: `sudo deploy/install.sh --entfernen`. Der öffentliche Listendienst läuft unter `http://nahero.de:24570`; neue Verwaltungsdienste melden sich dort standardmäßig.
