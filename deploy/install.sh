#!/usr/bin/env bash
# Installiert Koordinator und Relay (Docker) auf einem Linux-Server als systemd-Dienst.
#   sudo deploy/install.sh [--port 24570] [--ziel /opt/nivo-city-coordinator] [--ohne-relay]
#   sudo deploy/install.sh --entfernen
# Das Relay (iroh-relay, RELAY.md §8) läuft mit: install.sh schreibt COMPOSE_PROFILES=relay
# in deploy/.env, dann startet jedes `docker compose up` es mit. --ohne-relay nimmt es heraus.
set -euo pipefail
QUELLE="$(cd "$(dirname "$0")/.." && pwd)"
ZIEL=/opt/nivo-city-coordinator PORT="" ENTFERNEN=0 RELAY=1
DIENST=nivo-city-coordinator
while [ $# -gt 0 ]; do
  case "$1" in
    --ziel) ZIEL="$2"; shift ;;
    --port) PORT="$2"; shift ;;
    --entfernen) ENTFERNEN=1 ;;
    --ohne-relay) RELAY=0 ;;
    -h|--help) sed -n '2,7p' "$0"; exit 0 ;;
    *) echo "Unbekannte Option: $1" >&2; exit 2 ;;
  esac
  shift
done
[ "$(id -u)" -eq 0 ] || { echo "Bitte mit sudo ausführen." >&2; exit 1; }
[ "$(uname -s)" = Linux ] || { echo "Nur für Linux." >&2; exit 1; }

if [ "$ENTFERNEN" -eq 1 ]; then
  systemctl disable --now "$DIENST" 2>/dev/null || true
  rm -f "/etc/systemd/system/$DIENST.service" && systemctl daemon-reload
  [ -d "$ZIEL/deploy" ] && (cd "$ZIEL/deploy" && docker compose --profile relay down) || true
  rm -rf "$ZIEL" /usr/local/bin/nivo-city-dashboard
  echo "Entfernt (Konten bleiben in /nivo-city-coordinator/daten)."; exit 0
fi

# Relay-Profil in .env setzen bzw. (mit --ohne-relay) entfernen; Zertifikatsordner nur für
# Konfigurationen mit eigenem TLS/QAD (relay-qad.toml, relay-eigen.toml).
relay_einrichten() {
  local env="$1" profile konfig ordner
  profile="$(sed -n 's/^COMPOSE_PROFILES=//p' "$env" | tail -n1)"
  if [ "$RELAY" -eq 0 ]; then
    profile="$(printf '%s' "$profile" | tr ',' '\n' | grep -vx 'relay' | paste -sd, - || true)"
    sed -i '/^COMPOSE_PROFILES=/d' "$env"
    [ -z "$profile" ] || echo "COMPOSE_PROFILES=$profile" >>"$env"
    (cd "$ZIEL/deploy" && docker compose --profile relay rm -sf relay) >/dev/null 2>&1 || true
    return
  fi
  if [ -z "$profile" ]; then
    sed -i '/^COMPOSE_PROFILES=/d' "$env"
    echo "COMPOSE_PROFILES=relay" >>"$env"
  elif ! printf '%s' "$profile" | tr ',' '\n' | grep -qx 'relay'; then
    echo "Hinweis: COMPOSE_PROFILES=$profile in $env enthält kein relay; unverändert gelassen."
  fi
  konfig="$(sed -n 's/^RELAY_KONFIG=//p' "$env" | tail -n1)"
  # Eigener Server: 80/443 kommen aus der Zusatzdatei; COMPOSE_FILE gilt für jedes compose.
  if [ "$konfig" = relay-eigen.toml ] && ! grep -q '^COMPOSE_FILE=' "$env"; then
    echo "COMPOSE_FILE=docker-compose.yml:docker-compose.relay-eigen.yml" >>"$env"
  fi
  case "${konfig:-relay.toml}" in
    relay-qad.toml|relay-eigen.toml)
      ordner="$(sed -n 's/^RELAY_ZERTIFIKATE=//p' "$env" | tail -n1)"
      ordner="${ordner:-/nivo-city-coordinator/relay}"
      mkdir -p "$ordner" && chown 10002:10002 "$ordner"
      if [ "$konfig" = relay-qad.toml ] && [ ! -f "$ordner/default.crt" ]; then
        echo "Achtung: $ordner/default.crt und default.key fehlen (relay-qad.toml, deploy/HTTPS.md)."
      fi ;;
  esac
}

if ! command -v docker >/dev/null; then
  echo "Docker fehlt, installiere über get.docker.com …"
  curl -fsSL https://get.docker.com | sh
fi
docker compose version >/dev/null 2>&1 || { echo "docker compose (v2) fehlt." >&2; exit 1; }
systemctl enable --now docker

mkdir -p "$ZIEL"
mkdir -p /nivo-city-coordinator/daten && chown 10001:10001 /nivo-city-coordinator/daten
if [ "$QUELLE" != "$ZIEL" ]; then
  tar -C "$QUELLE" --exclude=./target --exclude=./.git --exclude=./deploy/.env -cf - . \
    | tar -C "$ZIEL" -xf -
fi
ENV="$ZIEL/deploy/.env"
touch "$ENV" && chmod 600 "$ENV"
if ! grep -q '^NPL_DB_SCHLUESSEL=' "$ENV"; then
  echo "NPL_DB_SCHLUESSEL=$(head -c 48 /dev/urandom | base64 | tr -dc 'A-Za-z0-9' | head -c 48)" >>"$ENV"
  echo "Neuer Datenbankschlüssel in $ENV – bitte zusätzlich sicher aufbewahren."
fi
[ -z "$PORT" ] || { sed -i '/^NPL_PORT=/d' "$ENV"; echo "NPL_PORT=$PORT" >>"$ENV"; }
relay_einrichten "$ENV"

cat >"/etc/systemd/system/$DIENST.service" <<UNIT
[Unit]
Description=Nivo City Serverliste (Docker Compose)
Requires=docker.service
After=docker.service network-online.target

[Service]
Type=oneshot
RemainAfterExit=yes
WorkingDirectory=$ZIEL/deploy
ExecStart=/usr/bin/docker compose up -d --build --remove-orphans
ExecStop=/usr/bin/docker compose --profile relay down
TimeoutStartSec=1800

[Install]
WantedBy=multi-user.target
UNIT
systemctl daemon-reload
systemctl enable "$DIENST"
systemctl restart "$DIENST"
install -m 0755 "$ZIEL/deploy/nivo-city-dashboard" /usr/local/bin/nivo-city-dashboard
p="$(sed -n 's/^NPL_PORT=//p' "$ENV")"
echo "Dashboard: nivo-city-dashboard (oder ssh -t <server> nivo-city-dashboard)"
echo "Installiert nach $ZIEL. Prüfen: curl http://127.0.0.1:${p:-24570}/health"
if grep -q '^COMPOSE_PROFILES=.*relay' "$ENV"; then
  r="$(sed -n 's/^RELAY_PORT=//p' "$ENV" | tail -n1)"
  echo "Relay: http://127.0.0.1:${r:-24573} (nur HTTP; davor ein TLS-Proxy für https://relay.nivo-game.de,"
  echo "  auf nahero.de Pangolin, siehe deploy/HTTPS.md). Prüfen: curl http://127.0.0.1:${r:-24573}/generate_204"
else
  echo "Relay: aus (--ohne-relay)."
fi
