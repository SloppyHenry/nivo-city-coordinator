# Anmeldung und Server-Spielstände (Konzept)

Stand 2026-11-30. **Nichts davon ist gebaut.** Umsetzung mit dem Multiplayer (Etappe G12, `docs/SPIELKONZEPT.md`); bis dahin gilt: kein Netzwerk-Code.

## 1. Entschieden

- Auf einem Server meldet man sich mit **Benutzername und Passwort** an.
- Geld, Besitz und Figur liegen beim Server (`SPIELKONZEPT.md` Abschnitt 10).
- **Passwort zurücksetzen** geht auf beiden Wegen: durch den Serverbetreiber und selbst per E-Mail.
- **Registrierung ist einstellbar:** offen oder nur mit Einladung. Zurzeit **nur mit Einladung**.
- **Ein Konto je Server**, kein zentraler Kontodienst.
- **Mehrere Figuren je Konto.**
- **Datenschutz wird eingebaut:** Hinweis, Konto löschen, Datenauskunft.
- Der Server bekommt eine **Web-Oberfläche** zur Verwaltung (`docs/SERVER_VERWALTUNG.md`).

Alles Weitere in diesem Dokument ist **Vorschlag** und vor der Umsetzung zu bestätigen.

## 2. Einzelspieler und Server

| | Einzelspieler | Server (Freunde, dauerhafte Stadt) |
|---|---|---|
| Anmeldung | keine, `spieler_id` = `"lokal"` | Benutzername und Passwort |
| Spielstand | lokale Datei, Speicherplätze, F5/F9 | je Figur beim Server, der Server speichert selbst |
| Laden durch den Spieler | ja | nein: nach der Figurenwahl ist man im letzten Stand |

Lokale Stände werden **nicht** auf einen Server übernommen, weil man sie auf dem eigenen Rechner ändern kann. Höchstens Name und Aussehen dürfen beim Anlegen der Figur mitkommen.

## 3. Ablauf

1. Hauptmenü „Mit Server verbinden“: Adresse, Benutzername, Passwort; „Konto anlegen“ und „Passwort vergessen“.
2. Der Client baut eine **verschlüsselte** Verbindung auf (`NetLink`: ENet mit DTLS oder WebSocket mit TLS). Ohne Verschlüsselung wird kein Passwort gesendet.
3. `registrieren` oder `anmelden` → `angemeldet` (mit Sitzungstoken) oder `fehler`.
4. Der Server **bindet die Konto-ID an die Verbindung**.
5. **Figurenwahl:** Figur wählen, neu anlegen (Charakter-Editor aus G2) oder löschen. Erst die Wahl legt die `spieler_id` der Verbindung fest (= Figur-ID); eine `spieler_id` aus der Nachricht wird nicht mehr geglaubt. Danach `hallo` → `willkommen` wie heute.
6. Beim nächsten Start meldet das gespeicherte Token an, ohne Passwort. „Abmelden“ macht es ungültig.

Neue Nachrichtenarten: `registrieren`, `anmelden` (Passwort oder Token), `angemeldet`, `abmelden`, `passwort_aendern`, `passwort_vergessen`, `figuren`, `figur_anlegen`, `figur_waehlen`, `figur_loeschen`, `konto_auskunft`, `konto_loeschen`.

### Registrierung und Einladungen

- Servereinstellung `registrierung`: `einladung` (Standard) oder `offen`.
- Bei `einladung` verlangt „Konto anlegen“ einen Einladungscode. Codes erzeugt der Betreiber in der Web-Oberfläche; Vorschlag: einmal gültig, Ablauf nach 7 Tagen, widerrufbar.
- Bei `offen` gelten die Begrenzungen aus Abschnitt 5; vorher muss der Datenschutzhinweis hinterlegt sein.

### Passwort zurücksetzen

| Weg | Ablauf |
|---|---|
| Betreiber | In der Web-Oberfläche einen Einmal-Code erzeugen und dem Spieler geben; beim Anmelden damit muss ein neues Passwort gesetzt werden. Der Betreiber sieht nie ein Passwort. |
| E-Mail | „Passwort vergessen“ schickt einen Code an die hinterlegte Adresse (einmal gültig, 30 Minuten). Die Antwort verrät nicht, ob es das Konto gibt. |

Die E-Mail-Adresse ist freiwillig (Vorschlag); ohne sie bleibt nur der Weg über den Betreiber. Sie wird per Code bestätigt. Der Versand braucht einen SMTP-Zugang in den Servereinstellungen; ist keiner eingetragen, ist der E-Mail-Weg ausgeblendet. Nach jedem Zurücksetzen verfallen alle Tokens.

### Figuren

- Höchstzahl je Konto einstellbar (Vorschlag: 3).
- Geld, Besitz, Lage, Ansehen und Akte gehören zur **Figur**.
- Je Konto ist immer nur eine Figur online.
- Missbrauch beachten: Figuren anlegen, Startgeld weitergeben, löschen. Vorschlag: Wartezeit nach dem Löschen, keine Übergabe von Geld zwischen eigenen Figuren.

## 4. Speicherung beim Server

```
user://server/
├── einstellungen.json                      Servereinstellungen (SMTP-Passwort besonders schützen)
├── einladungen.json                        Hashes der Codes, Ablauf, verbraucht von
├── konten/<konto_id>.json                  Benutzername, E-Mail, Passwort-Hash, Salt, Verfahren und Parameter,
│                                           Token-Hashes, Sperre, bestätigter Datenschutzhinweis
└── spieler/<konto_id>/<figur_id>.json      profil, geld, spieler (Lage)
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

## 6. Datenschutz

- **Hinweis:** Beim Anlegen des Kontos anzeigen und bestätigen lassen; Version und Zeitpunkt speichern, bei Änderung erneut zeigen. Den Text trägt der Betreiber ein; rechtlich prüfen lässt ihn der Betreiber.
- **Datensparsamkeit:** Pflicht sind nur Benutzername und Passwort. IP-Adressen nur für Schutz vor Missbrauch und in Protokollen, Löschung nach 7 Tagen (einstellbar).
- **Datenauskunft:** im Spiel und durch den Betreiber; eine JSON-Datei mit Konto, Figuren, Buchungen und Protokolleinträgen, ohne Hashes.
- **Konto löschen:** im Spiel (mit Passwort) und durch den Betreiber; entfernt Konto, E-Mail, Tokens und alle Figuren. Protokolle behalten höchstens eine ID ohne Namen. Auch in Sicherungen läuft die Aufbewahrung ab.

## 7. Was der Stand nach G1 dafür braucht

- `ServerCore.handle` bekommt die Verbindung als Absender mitgeteilt; nur angemeldete Verbindungen dürfen spielen.
- `ServerCore` trennt die Spieler schon nach ID; neu ist das Speichern je Konto statt `GameHost.snapshot()`.
- Anmeldung in eigene Klassen (`src/game/server/auth/`), nicht in `ServerCore`.

## 8. Offen

1. Hash-Verfahren und Aufbau (Abschnitt 5, `SERVER_VERWALTUNG.md` Abschnitt 4).
2. E-Mail-Adresse freiwillig (Vorschlag) oder Pflicht?
3. Höchstzahl der Figuren je Konto (Vorschlag 3).
4. Gehören Ansehen und Akte zur Figur (Vorschlag) oder zum Konto? Sonst entgeht man Strafen durch Figurenwechsel.
