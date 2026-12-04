#!/bin/sh
# Sichert die (verschlüsselte) Datenbank des Koordinators samt Signierschlüssel nach
# ${SICHERUNG:-$HOME/sicherungen/nivo-city-koordinator}/<datum>/ und behält 14 Stände.
# Der Dienst sichert sich selbst täglich ins Volume `sicherung`; dieses Skript holt
# zusätzlich einen Stand auf den Host (von Hand oder per cron/Timer, wo vorhanden).
set -eu
CONTAINER="${CONTAINER:-nivo-city-koordinator}"
ZIEL="${SICHERUNG:-$HOME/sicherungen/nivo-city-koordinator}"
BEHALTEN="${BEHALTEN:-14}"
STAND="$ZIEL/$(date +%Y-%m-%d_%H%M)"

docker exec "$CONTAINER" curl -fsS -X POST http://127.0.0.1:24571/admin/sichern >/dev/null
mkdir -p "$STAND"
chmod 700 "$ZIEL"
docker cp -q "$CONTAINER:/data/sicherung/." "$STAND/"
chmod 600 "$STAND"/*
test -s "$STAND/koordinator.db"

# Älteste Stände über BEHALTEN hinaus entfernen.
ls -1d "$ZIEL"/*/ 2>/dev/null | sort | head -n "-$BEHALTEN" | while read -r alt; do rm -rf "$alt"; done
echo "Sicherung: $STAND"
