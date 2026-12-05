# Nivo City Coordinator

Zentrale Dienste für Nivo City (Rust): öffentliche Serverliste, zentrale Konten mit signierten Ed25519-Tokens, globale Sperren, ein Terminal-Dashboard und ein abgesichertes Web-Dashboard (`docs/WEB_DASHBOARD.md`).

- Prüfen: `./tools/check.sh`
- Schnittstelle: `liste/src/api.rs` (öffentlich), `liste/src/admin.rs` (nur 127.0.0.1, für das Dashboard)
- Docker: `deploy/`, Doku: `docs/SERVERLISTE.md`, `docs/ANMELDUNG.md`

## Installation auf einem Linux-Server

Docker Compose mit systemd-Dienst `nivo-city-coordinator` (Port 24570), das Relay läuft mit
(HTTP auf 127.0.0.1:24573, TLS davor macht ein Proxy, siehe `deploy/HTTPS.md`):

```bash
sudo deploy/install.sh [--port 24570] [--ohne-relay]
```

Das Relay hängt am Compose-Profil `relay`. install.sh schreibt dafür `COMPOSE_PROFILES=relay`
in `deploy/.env`, sofern dort noch kein `COMPOSE_PROFILES` steht; damit startet jedes
`docker compose up -d` das Relay mit. `--ohne-relay` nimmt das Profil wieder heraus und
stoppt den Relay-Container. Wo install.sh nicht läuft (nahero.de, kein sudo), die Zeile
`COMPOSE_PROFILES=relay` einmal von Hand in `deploy/.env` eintragen.

Dashboard auf dem Server: `nivo-city-dashboard` (bzw. `ssh -t <server> nivo-city-dashboard`); Tasten 1–5 Reiter (3 = Server-IDs mit Code, direkt/Relay, Relay-Bytes), `/` Spieler suchen, `b` sperren, `u` entsperren, `q` Ende.

Web-Dashboard: einmal `docker exec -it nivo-city-koordinator npv-liste betreiber` (Passwort + TOTP), dann `ssh -L 24572:127.0.0.1:24572 <server>` und `http://localhost:24572`. Details und Schutzmaßnahmen: `docs/WEB_DASHBOARD.md`.
Daten (Konten-Datenbank, Signierschlüssel) liegen im Host-Ordner `/nivo-city-coordinator/daten` (Bind-Mount, uid 10001; `NPL_DATENORDNER`). Sicherung: `deploy/sichern.sh` (täglich per cron, behält 14 Stände).
Datenschutz: Hinweis unter `GET /datenschutz` (Text in `deploy/datenschutz.txt` oder Datei aus `NPL_DATENSCHUTZ`), Auskunft und Löschen per `POST /konto/auskunft` und `/konto/loeschen`.

Entfernen: `sudo deploy/install.sh --entfernen`. Der Koordinator zieht nach `https://nivo-game.de` (bis zum Umzug läuft er unter `http://nahero.de:24570`); neue Verwaltungsdienste melden sich standardmäßig bei nivo-game.de.

**Vermittlung und Relay** (Server ohne Portfreigabe, `nivo-city/docs/server/RELAY.md`): Schnittstelle `/v1/…` in `liste/src/v1.rs`, Logik in `liste/src/vermittlung.rs`. Das Relay (`iroh-relay` 1.6) startet über das Profil `relay` mit (siehe oben; Standard `deploy/relay.toml`: nur HTTP auf 127.0.0.1:24573 hinter einem TLS-Proxy wie Pangolin; `relay-qad.toml` zusätzlich mit QUIC-Adressermittlung auf 7842 udp; `relay-eigen.toml` mit eigenem Let's Encrypt auf 80/443. Siehe `deploy/HTTPS.md`). Lokal zum Testen: `iroh-relay --dev` (Port 3340, ohne TLS).
