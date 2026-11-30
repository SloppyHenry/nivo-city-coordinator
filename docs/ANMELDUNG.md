# Anmeldung und Server-Spielstände (Konzept)

Stand 2026-11-30. **Nichts davon ist gebaut.** Umsetzung mit dem Multiplayer (Etappe G12, `docs/SPIELKONZEPT.md`); bis dahin gilt: kein Netzwerk-Code.

## 1. Entschieden

- Auf einem Server meldet man sich mit **Benutzername und Passwort** an.
- Geld, Besitz und Figur liegen beim Server (`SPIELKONZEPT.md` Abschnitt 10).

Alles Weitere in diesem Dokument ist **Vorschlag** und vor der Umsetzung zu bestätigen.

## 2. Einzelspieler und Server

| | Einzelspieler | Server (Freunde, dauerhafte Stadt) |
|---|---|---|
| Anmeldung | keine, `spieler_id` = `"lokal"` | Benutzername und Passwort |
| Spielstand | lokale Datei, Speicherplätze, F5/F9 | je Konto beim Server, der Server speichert selbst |
| Laden durch den Spieler | ja | nein: nach der Anmeldung ist man im letzten Stand |

Lokale Stände werden **nicht** auf einen Server übernommen, weil man sie auf dem eigenen Rechner ändern kann. Höchstens Name und Aussehen dürfen beim Anlegen der Figur mitkommen.

## 3. Ablauf

1. Hauptmenü „Mit Server verbinden“: Adresse, Benutzername, Passwort; Verweis „Konto anlegen“.
2. Der Client baut eine **verschlüsselte** Verbindung auf (`NetLink`: ENet mit DTLS oder WebSocket mit TLS). Ohne Verschlüsselung wird kein Passwort gesendet.
3. `registrieren` oder `anmelden` → `angemeldet` (mit Sitzungstoken) oder `fehler`.
4. Der Server **bindet die Konto-ID an die Verbindung**. Danach `hallo` → `willkommen` wie heute; eine `spieler_id` aus der Nachricht wird nicht mehr geglaubt.
5. Hat das Konto noch keine Figur, öffnet sich der Charakter-Editor (G2).
6. Beim nächsten Start meldet das gespeicherte Token an, ohne Passwort. „Abmelden“ macht es ungültig.

Neue Nachrichtenarten: `registrieren`, `anmelden` (Passwort oder Token), `angemeldet`, `abmelden`, `passwort_aendern`.

## 4. Speicherung beim Server

```
user://server/
├── konten/<konto_id>.json        Benutzername, Passwort-Hash, Salt, Verfahren und Parameter, Token-Hashes
└── spieler/<konto_id>/stand.json profil, geld, spieler (Lage)
```

- Die Uhr gehört zur Welt, nicht zum Konto.
- Konto und Figur sind getrennt: Der Benutzername dient nur der Anmeldung, der Figurenname (`PlayerName`, G2) ist sichtbar.
- Gespeichert wird bei Änderungen an Geld und Besitz, regelmäßig und beim Trennen, atomar wie bei `SaveGame`.

## 5. Sicherheit

- Passwörter nie im Klartext speichern oder protokollieren. Je Konto eigener Salt (`Crypto.generate_random_bytes`).
- Hash-Verfahren langsam und speicherhart: **Argon2id**. Godot bringt es nicht mit (ebenso wenig bcrypt, scrypt oder fertiges PBKDF2). Wege: GDExtension mit libsodium (Vorzug), PBKDF2-HMAC-SHA256 in GDScript (vorher messen, ob genug Runden tragbar sind) oder ein eigener Anmeldedienst vor dem Spielserver. Entscheidung vor der Umsetzung.
- Das Hashen darf die Spielschleife des Servers nicht anhalten (eigener Thread).
- Regeln: Benutzername 3–20 Zeichen (Buchstaben, Ziffern, `-`, `_`), eindeutig ohne Groß-/Kleinschreibung; Passwort mindestens 10 Zeichen, höchstens 128.
- Falscher Name und falsches Passwort ergeben dieselbe Meldung. Nach 5 Fehlversuchen wachsende Wartezeit je Konto und Adresse; Registrierungen je Adresse begrenzen.
- Token: 32 Zufallsbytes, der Server speichert nur den Hash, Ablauf nach 30 Tagen ohne Nutzung. Der Client speichert das Token, nie das Passwort.
- Bei `passwort_aendern` verfallen alle anderen Tokens.
- Eine zweite Anmeldung desselben Kontos trennt die ältere Verbindung.

## 6. Was der Stand nach G1 dafür braucht

- `ServerCore.handle` bekommt die Verbindung als Absender mitgeteilt; nur angemeldete Verbindungen dürfen spielen.
- `ServerCore` trennt die Spieler schon nach ID; neu ist das Speichern je Konto statt `GameHost.snapshot()`.
- Anmeldung in eigene Klassen (`src/game/server/auth/`), nicht in `ServerCore`.

## 7. Offen

1. Passwort vergessen: Setzt der Serverbetreiber zurück (Vorschlag, keine E-Mail nötig) oder gibt es E-Mail-Versand?
2. Darf sich jeder registrieren, oder braucht es eine Einladung (Vorschlag für Freundes-Server)?
3. Ein Konto je Server (Vorschlag) oder ein gemeinsames Konto für alle Server (braucht einen zentralen Dienst)?
4. Mehrere Figuren je Konto?
5. Öffentlicher Betrieb: Datenschutzhinweis, Konto löschen, Datenauskunft.
