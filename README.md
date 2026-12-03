# Lowlight Coordinator

Zentrale Dienste für Lowlight (Rust): öffentliche Serverliste, zentrale Konten mit signierten Ed25519-Tokens, globale Sperren und ein Terminal-Dashboard.

- Prüfen: `./tools/check.sh`
- Schnittstelle: `liste/src/api.rs` (öffentlich), `liste/src/admin.rs` (nur 127.0.0.1, für das Dashboard)
- Docker: `deploy/`, Doku: `docs/SERVERLISTE.md`, `docs/ANMELDUNG.md`

## Installation auf einem Linux-Server

Docker Compose mit systemd-Dienst `lowlight-coordinator` (Port 24570):

```bash
sudo deploy/install.sh [--port 24570]
```

Dashboard auf dem Server: `lowlight-dashboard` (bzw. `ssh -t <server> lowlight-dashboard`); Tasten 1–4 Reiter, `/` Spieler suchen, `b` sperren, `u` entsperren, `q` Ende.
Daten (Konten-Datenbank, Signierschlüssel) liegen im Volume `lowlight-coordinator_koordinator`: sichern.

Entfernen: `sudo deploy/install.sh --entfernen`. Der öffentliche Listendienst läuft unter `http://nahero.de:24570`; neue Verwaltungsdienste melden sich dort standardmäßig.
