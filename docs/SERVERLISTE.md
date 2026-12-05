# Multiplayer-Menü und Serversuche (Konzept)

Stand 2026-11-30. **Nichts davon ist gebaut.** Gehört zum Multiplayer (Etappe G12). Anmeldung: `docs/ANMELDUNG.md`.

## 1. Entschieden

Im Spiel gibt es unter **Multiplayer** einen Menüeintrag, mit dem man sich **direkt mit einem Server verbindet** oder **Server sucht** und sieht, **welche gerade aktiv sind**. Die **zentrale Serverliste betreibt der Entwickler des Spiels selbst** (entschieden 2026-11-30). Alles Weitere ist **Vorschlag**.

## 2. Menü

| Reiter | Inhalt |
|---|---|
| Direkt verbinden | Adresse (und Port) eingeben |
| Im Heimnetz | selbst gefundene Server im eigenen Netz |
| Internet | Server aus der zentralen Liste, mit Suche und Filtern (freie Plätze, Registrierung offen, Regeln) |
| Meine Server | Favoriten und zuletzt besuchte |

Je Server: Name, Beschreibung, Spieler online / Höchstzahl, Ping, Registrierung (offen oder Einladung), Spielversion, wichtigste Regeln, Status (online, Wartung, nicht erreichbar). Andere Spielversion: sichtbar, aber nicht wählbar. Bedienbar mit Maus, Tastatur und Gamepad.

## 3. Woher die Angaben kommen

- **Statusabfrage:** Jeder Verwaltungsdienst beantwortet ohne Anmeldung eine kleine Abfrage mit den Angaben aus Abschnitt 2, ohne Spielernamen, mit Begrenzung der Anfragen.
- **Heimnetz:** Der Server antwortet auf eine Rundfrage per UDP. Das braucht nichts Zentrales und ist der erste Schritt.
- **Internet:** Server finden sich nicht von selbst. Nötig ist ein kleiner **Listendienst** (Rust): Server melden sich dort regelmäßig, ohne Meldung verschwinden sie nach wenigen Minuten. Er speichert **keine Konten** und keine Spielerdaten.
- Ein Server erscheint nur in der Liste, wenn sein Betreiber das einschaltet (Standard: aus).

## 4. Sicherheit

- Konten gelten je Server. Ein falscher Server in der Liste könnte Passwörter abgreifen: Beim ersten Verbinden Adresse anzeigen und darauf hinweisen, für jeden Server ein eigenes Passwort zu nehmen.
- Tokens speichert das Spiel je Server und sendet sie nur an diesen (erkannt am Zertifikat).
- Angaben aus der Liste sind fremde Texte: Länge begrenzen, nur als reinen Text anzeigen.

## 5. Schritte und Offenes

Reihenfolge: Direkt verbinden und Meine Server (G12b) → Heimnetz (G12c) → Listendienst, sobald Server im Internet stehen.

Als Betreiber der Liste fallen dort Serveradressen und IP-Adressen der Anfragenden an: Er braucht einen eigenen Datenschutzhinweis und Löschfristen.

Offen:
1. Prüft der Listendienst die Server (z. B. Rückfrage, Sperrliste)?

## Vermittlung: Server-ID und Einladungscode (`/v1`)

Umsetzung von `nivo-city/docs/server/RELAY.md` §3–5. Abweichung vom Konzept: Die Anmeldung läuft über **HTTP statt einer WebSocket-Verbindung**. Der Server holt je Meldung eine Herausforderung (`POST /v1/server/herausforderung`) und signiert `nivo-server:<zweck>:<nonce>:<id>` mit seinem iroh-Schlüssel (Ed25519, Signatur als Hex). Erneuerung alle 60 s; nach 120 s ohne Erneuerung gilt der Server als offline.

| Weg | Zweck |
|---|---|
| `POST /v1/server/anmelden` | Adressen, Relay, Name, Version, Passwort-Flag, öffentlich, Spieler, Verbindungen direkt/Relay, Relay-Bytes → `{code}` |
| `POST /v1/server/abmelden` | sofort offline |
| `POST /v1/server/code_neu` | neuer Code, der alte gilt nicht mehr |
| `GET /v1/aufloesen/<code oder id>` | `{id, code, online, relay, adressen, name, version, passwort}`; 30 je Minute, 300 je Tag und IP |
| `POST /v1/relay/zugang` | Zugangsprüfung für `iroh-relay` (`access.http`); `false` nur für gesperrte IDs |

- **ID-Form:** Base32 (RFC 4648, klein, 52 Zeichen); Hex (64 Zeichen) wird auch angenommen. iroh selbst zeigt Hex an, liest aber beide Formen.
- **Codes** liegen dauerhaft in `server_codes`, alles andere nur im Speicher.
- **Sperren:** `POST /admin/server/sperren` nimmt auch eine Server-ID (Hex oder Base32); dann gibt es keine Auflösung, keine Anmeldung und kein Relay mehr. Dashboard: Reiter „3 Server-IDs“.
- **Liste:** Server mit `oeffentlich: true` erscheinen in `GET /server` mit der Adresse `nivo://join/<id>`.
