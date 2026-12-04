# Koordinator über HTTPS (nivo-game.de)

Ziel: Spiele und Server sprechen den Koordinator nur über `https://nivo-game.de` an,
das Relay über `https://relay.nivo-game.de`. Port 24570 ist von außen zu.

Das sind die Standardwerte im Spiel (Serverliste, Auflösen von Codes) und im
Verwaltungsdienst (`NPV_VERMITTLUNG`, `LISTENDIENST`, `NPV_RELAY_URL`). Bis zum Umzug
läuft der Koordinator noch unter `http://nahero.de:24570`. Neue Server und Spiele
erreichen ihn erst, wenn die Schritte unten erledigt sind.

## 1. DNS

- `A`/`AAAA` für `nivo-game.de` und `relay.nivo-game.de` auf den Rechner.

## 2. Ports

| Port | Wer | Zweck |
|---|---|---|
| 443 tcp | Proxy (SNI-Weiche) | `nivo-game.de` → Koordinator, `relay.nivo-game.de` → Relay |
| 80 tcp | Proxy bzw. Relay | Let's Encrypt (HTTP-Challenge) |
| 7842 udp | Relay | Ermittlung der öffentlichen Adresse (QUIC) |

Koordinator und Relay wollen beide 443. Auf einem Rechner braucht es deshalb eine
Weiche nach Servername (SNI):

- `nivo-game.de`: TLS endet am Proxy (Let's Encrypt), weiter per HTTP an
  `127.0.0.1:24570`.
- `relay.nivo-game.de`: entweder **TLS-Durchleitung** (kein Aufbrechen) an den Relay-Container,
  der sein Zertifikat selbst holt (`relay-eigen.toml`), oder TLS endet am Proxy und das Relay
  läuft ohne eigenes TLS dahinter (`relay.toml`, so auf nahero.de, siehe unten). Beides
  funktioniert mit iroh-relay 1.6. Die zweite Variante ist lokal belegt (RELAY.md §8).

Geeignet sind Caddy mit dem Modul `layer4` oder Traefik (TCP-Router mit
`HostSNI` und `passthrough`).

Läuft nivo-game.de **auf einem eigenen Rechner ohne anderen Proxy**, entfällt die
Weiche, wenn das Relay eine eigene IP bekommt oder der Koordinator auf einen zweiten
Rechner geht. Auf **nahero.de** belegt Pangolin 80/443; dort gilt der Abschnitt
„Übergang: nahero.de mit Pangolin“.

## Übergang: nahero.de mit Pangolin

Solange `nivo-game.de` per DNS auf nahero.de zeigt, macht **Pangolin** TLS für beide
Namen. Koordinator und Relay laufen dort nur mit HTTP. **Pangolin selbst nicht ändern**;
die zwei Ressourcen legt der Betreiber in der Pangolin-Oberfläche an.

**Relay läuft mit.** Auf nahero.de läuft install.sh nicht (kein sudo), deshalb einmal von
Hand in `deploy/.env` eintragen:

```
COMPOSE_PROFILES=relay
```

Danach startet jedes Update (Quelle per tar kopieren, `docker compose up -d --build`)
Koordinator **und** Relay. Für Variante B unten zusätzlich
`COMPOSE_FILE=docker-compose.yml:docker-compose.pangolin.yml` in `.env`, dann braucht auch
dafür kein Aufruf ein `-f`.

| Ressource | Ziel | Einstellungen |
|---|---|---|
| `nivo-game.de` | Koordinator, Port 24570 (HTTP) | Authentifizierung **aus** (Spiele und Server rufen die API direkt auf) |
| `relay.nivo-game.de` | Relay, Port 24573 (HTTP) | Authentifizierung **aus**; WebSockets müssen durchgehen (Pfad `/relay`, `Upgrade: websocket`; Traefik reicht das ohne Zusatzregel weiter) |

**Wie Pangolin die Dienste erreicht.** Traefik läuft bei Pangolin in einem Container. Dort
ist `127.0.0.1` der Container selbst, nicht der Host. Eine Ressource mit Ziel `127.0.0.1:24570`
klappt also nur, wenn Traefik im Host-Netz läuft. Bitte vorher nachsehen, wie die vorhandenen
Pangolin-Ressourcen auf nahero.de ihr Ziel angeben, und dieselbe Art wählen:

- **Variante A, Host-Port:** Koordinator und Relay auf eine Adresse binden, die der
  Traefik-Container erreicht (`127.0.0.1` nur bei Host-Netz, sonst etwa die Docker-Brücke
  `172.17.0.1`). Ziel in Pangolin: diese Adresse mit Port 24570 bzw. 24573.
  ```
  NPL_BIND=127.0.0.1        # bzw. 172.17.0.1
  RELAY_BIND=127.0.0.1      # bzw. 172.17.0.1
  NPL_PROXY=127.0.0.1       # bzw. das Netz, aus dem Traefik kommt, z. B. 172.16.0.0/12
  ```
  `docker compose up -d --build`
- **Variante B, gemeinsames Docker-Netz:** `docker-compose.pangolin.yml` hängt Koordinator
  und Relay zusätzlich in Pangolins Netz (`PANGOLIN_NETZ`, oft `pangolin`). Ziel in Pangolin:
  `nivo-city-koordinator:24570` und `nivo-city-relay:24573`. Port 24570 nach außen dann ganz
  zumachen (`NPL_BIND=127.0.0.1`) und `NPL_PROXY` auf Pangolins Netz setzen (Adresse aus
  `docker network inspect pangolin`, z. B. `172.18.0.0/16`).
  ```
  COMPOSE_FILE=docker-compose.yml:docker-compose.pangolin.yml   # in deploy/.env
  ```
  `docker compose up -d --build`

**So ist es auf nahero.de eingerichtet (2026-12-04):** keine Pangolin-Ressourcen, sondern
zwei Router direkt in Traefiks Dateikonfiguration (`/opt/pangolin/config/traefik/dynamic_config.yml`,
Sicherung daneben `dynamic_config.yml.vor-nivo-2026-12-04`): `nivo-game.de` →
`http://172.19.0.1:24570`, `relay.nivo-game.de` → `http://172.19.0.1:24573`. `172.19.0.1`
ist das Gateway von Traefiks Netz `pangolin_frontend` (Traefik teilt das Netz von gerbil).
Ein Pangolin-Update kann die Datei überschreiben; danach prüfen. Passend dazu in `.env`:
```
NPL_BIND=172.19.0.1
RELAY_BIND=172.19.0.1
NPL_PROXY=172.19.0.0/16
COMPOSE_PROFILES=relay
```
Nicht `127.0.0.1`: Das erreicht Traefik aus seinem Container nicht.

**UDP 7842 (QUIC-Adressermittlung, QAD).** Darüber erfahren Spiel und Verwaltungsdienst
ihre öffentliche Adresse; ohne sie klappt Hole Punching hinter NAT seltener und mehr
Verkehr läuft übers Relay. iroh-relay 1.6 verlangt für QAD ein Zertifikat, das die Clients
für `relay.nivo-game.de` akzeptieren. Das Zertifikat von Pangolin bleibt bei Pangolin.

- Ohne eigenes Zertifikat: `relay.toml` (Standard), kein QAD. Relay und Hole Punching
  funktionieren trotzdem. Öffentliche Adressen gibt es dann nur über Portfreigabe per
  UPnP/PCP/NAT-PMP am Router (iroh macht das selbst, falls der Router es kann).
- Mit Zertifikat (z. B. Let's Encrypt per DNS-01 für `relay.nivo-game.de`, als
  `default.crt`/`default.key` im Zertifikatsordner `RELAY_ZERTIFIKATE`):
  `RELAY_KONFIG=relay-qad.toml` in `.env` und **UDP 7842 in der Firewall freigeben**.
  Erneuerte Zertifikate übernimmt das Relay ohne Neustart.

Die Captive-Portal-Prüfung der Clients (`http://relay.nivo-game.de/generate_204`) läuft
dann über Pangolins Port 80. Leitet Pangolin auf HTTPS um, schlägt sie fehl; das kostet
nur diese eine Erkennung (WLAN-Anmeldeseiten), sonst nichts.

Prüfen nach dem Einrichten:

```
curl https://nivo-game.de/health                          # → ok
curl -s -o /dev/null -w '%{http_code}\n' https://relay.nivo-game.de/generate_204   # → 204
curl -s -o /dev/null -w '%{http_code}\n' https://relay.nivo-game.de/ping           # → 200
```

## 3. Port 24570 schließen

In `deploy/.env`:

```
NPL_BIND=127.0.0.1
```

Danach `docker compose up -d` (das Relay startet mit, sobald `COMPOSE_PROFILES=relay` in
`.env` steht).

## 4. Absender-IP

Hinter dem Proxy sieht der Koordinator nur dessen IP. Damit die Bremsen je Spieler-IP
wirken, in `.env` die Proxy-IP eintragen, z. B. `NPL_PROXY=127.0.0.1` (bzw.
`172.17.0.1`, wenn der Proxy im Container läuft; welche IP ankommt, zeigt
`docker logs nivo-city-koordinator` oder das Protokoll im Dashboard). Nur von dort wird
`X-Forwarded-For` geglaubt.

## 5. Prüfen

```
curl https://nivo-game.de/health          # → ok
curl -s -o /dev/null -w '%{http_code}\n' https://relay.nivo-game.de/generate_204   # → 204
```

Danach im Spiel „Mehrspieler → Server suchen“ öffnen (Standard ist `https://nivo-game.de`)
und einen Testserver per Einladungscode erreichen.

