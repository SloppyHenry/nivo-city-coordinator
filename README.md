# Lowlight Coordinator

Zentrale Dienste für Lowlight (Rust): öffentliche Serverliste, später die zentrale Anmeldung mit signierten Ed25519-Tokens.

- Prüfen: `./tools/check.sh`
- Docker: `deploy/Dockerfile.liste`, Doku: `docs/SERVERLISTE.md`, `docs/ANMELDUNG.md`

## Installation auf einem Linux-Server

Docker Compose mit systemd-Dienst `lowlight-coordinator` (Port 24570):

```bash
sudo deploy/install.sh [--port 24570]
```

Entfernen: `sudo deploy/install.sh --entfernen`. Der öffentliche Listendienst läuft unter `http://nahero.de:24570`; neue Verwaltungsdienste melden sich dort standardmäßig.
