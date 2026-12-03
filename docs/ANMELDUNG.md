# Anmeldung und Server-Spielstände (Konzept)

Stand 2026-11-30. **Nichts davon ist gebaut.** Umsetzung mit dem Multiplayer (Etappe G12, `docs/SPIELKONZEPT.md`); bis dahin gilt: kein Netzwerk-Code.

## 1. Entschieden

- Auf einem Server meldet man sich mit **Benutzername und Passwort** an.
- **Anmeldemaske beim Spielstart, auch im Einzelspieler** (entschieden 2026-12-03): Registrieren mit Benutzername, E-Mail, Passwort, Passwort bestätigen; Anmelden mit Benutzername oder E-Mail und Passwort. Die E-Mail dient zum Zurücksetzen des Passworts.
- Geld, Besitz und Figur liegen beim Server (`SPIELKONZEPT.md` Abschnitt 10).
- **Passwort zurücksetzen** geht auf beiden Wegen: durch den Serverbetreiber und selbst per E-Mail.
- **Registrierung ist einstellbar:** offen oder nur mit Einladung. Zurzeit **nur mit Einladung**.
- ~~Ein Konto je Server, kein zentraler Kontodienst.~~ **Ersetzt am 2026-12-03:** **Zentrale Identität beim Koordinator** (Benutzername, E-Mail, Passwort, Zurücksetzen per E-Mail, weltweit eindeutige Namen). Er stellt nach der Anmeldung ein signiertes Token aus (Ed25519, kurze Laufzeit, Erneuerung); Spielserver prüfen es selbst mit dem öffentlichen Schlüssel, ohne Rückfrage. Alles Spielbezogene bleibt **je Server**: Figuren, Geld, Besitz, Rollen, Bann und Whitelist. Zusätzlich ist eine globale Sperre beim Koordinator möglich. Ausnahme **Offline/LAN**: private Server und Einzelspieler ohne Netz nutzen lokale Konten.
- **Mehrere Figuren je Konto.**
- **Datenschutz wird eingebaut:** Hinweis, Konto löschen, Datenauskunft.
- Der Server bekommt eine **Web-Oberfläche** zur Verwaltung (`docs/SERVER_VERWALTUNG.md`).
- **Eigener Verwaltungsdienst** neben dem Spielserver: Er führt Konten, prüft Passwörter, verschickt E-Mails und liefert die Web-Oberfläche. Regeln und Figuren bleiben beim Spielserver.

- Die Verbindung zwischen Client und Server ist **verschlüsselt** (`SERVER_VERWALTUNG.md` Abschnitt 3).

Alles Weitere in diesem Dokument ist **Vorschlag** und vor der Umsetzung zu bestätigen.

## 2. Einzelspieler und Server

| | Einzelspieler | Server (Freunde, dauerhafte Stadt) |
|---|---|---|
| Anmeldung | Anmeldemaske wie am Server, Konto lokal beim eingebauten Server (entschieden 2026-12-03, ersetzt „keine“) | Benutzername und Passwort |
| Spielstand | lokale Datei, Speicherplätze, F5/F9 | je Figur beim Server, der Server speichert selbst |
| Laden durch den Spieler | ja | nein: nach der Figurenwahl ist man im letzten Stand |

Lokale Stände werden **nicht** auf einen Server übernommen, weil man sie auf dem eigenen Rechner ändern kann. Höchstens Name und Aussehen dürfen beim Anlegen der Figur mitkommen.

## 3. Ablauf

1. Hauptmenü „Multiplayer“: Server wählen (`SERVERLISTE.md`), dann Benutzername und Passwort; „Konto anlegen“ und „Passwort vergessen“.
2. Das Spiel meldet sich per **HTTPS beim Verwaltungsdienst** an (oder legt ein Konto an) und bekommt ein Sitzungstoken. Ohne Verschlüsselung wird kein Passwort gesendet.
3. Das Spiel baut die verschlüsselte Verbindung zum **Spielserver** auf (`NetLink`: ENet mit DTLS oder WebSocket mit TLS) und zeigt mit `anmelden` nur das Token.
4. Der Spielserver fragt den Dienst über die lokale Verbindung, zu welchem Konto das Token gehört, und **bindet die Konto-ID an die Verbindung** → `angemeldet` oder `fehler`.
5. **Figurenwahl** beim Spielserver: Figur wählen, neu anlegen (Charakter-Editor aus G2) oder löschen. Erst die Wahl legt die `spieler_id` der Verbindung fest (= Figur-ID); eine `spieler_id` aus der Nachricht wird nicht mehr geglaubt. Danach `hallo` → `willkommen` wie heute.
6. Beim nächsten Start wird das gespeicherte Token verwendet, ohne Passwort. „Abmelden“ macht es beim Dienst ungültig, der Spielserver trennt die Verbindung.

| Strecke | Inhalt |
|---|---|
| Spiel → Dienst (HTTPS) | Konto anlegen, anmelden, abmelden, Passwort ändern und vergessen, Datenauskunft, Konto löschen |
| Spiel → Spielserver (neue Nachrichten) | `anmelden` (Token), `angemeldet`, `figuren`, `figur_anlegen`, `figur_waehlen`, `figur_loeschen` |
| Dienst ↔ Spielserver (nur lokal, mit gemeinsamem Geheimnis) | Token prüfen, Konto trennen, Figuren liefern und löschen, Einstellungen, Messwerte |

Ist der Dienst nicht erreichbar, nimmt der Spielserver keine neuen Anmeldungen an; wer schon spielt, spielt weiter.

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

## 4. Speicherung

```
Verwaltungsdienst (MariaDB)
├── Servereinstellungen zu Konten, E-Mail (SMTP-Passwort besonders schützen), Datenschutzhinweis
├── Einladungen      Hashes der Codes, Ablauf, verbraucht von
├── Konten           Benutzername, E-Mail, Passwort-Hash, Salt und Parameter, Token-Hashes, Sperre,
│                    bestätigter Datenschutzhinweis
└── Verwalter-Konten und Verwaltungsprotokoll

Spielserver (user://server/)
├── welt.json                               Uhr, Spieleinstellungen
└── spieler/<konto_id>/<figur_id>.json      profil, geld, spieler (Lage)
```

- Die Uhr gehört zur Welt, nicht zum Konto.
- Der Spielserver kennt weder Passwort-Hashes noch E-Mail-Adressen; der Dienst schreibt keine Spielstände.
- Konto und Figur sind getrennt: Der Benutzername dient nur der Anmeldung, der Figurenname (`PlayerName`, G2) ist sichtbar.
- Figuren werden bei Änderungen an Geld und Besitz, regelmäßig und beim Trennen gespeichert, atomar wie bei `SaveGame`.

## 5. Sicherheit

- Passwörter nie im Klartext speichern oder protokollieren; nur der Dienst sieht sie. Je Konto eigener Salt.
- Hash-Verfahren: **Argon2id** aus einer erprobten Bibliothek des Dienstes.
- Regeln: Benutzername 3–20 Zeichen (Buchstaben, Ziffern, `-`, `_`), eindeutig ohne Groß-/Kleinschreibung; Passwort mindestens 10 Zeichen, höchstens 128.
- Falscher Name und falsches Passwort ergeben dieselbe Meldung. Nach 5 Fehlversuchen wachsende Wartezeit je Konto und Adresse; Registrierungen je Adresse begrenzen.
- Token: 32 Zufallsbytes, der Dienst speichert nur den Hash, Ablauf nach 30 Tagen ohne Nutzung. Der Client speichert das Token, nie das Passwort.
- Bei `passwort_aendern` verfallen alle anderen Tokens.
- Eine zweite Anmeldung desselben Kontos trennt die ältere Verbindung.

## 6. Datenschutz

- **Hinweis:** Beim Anlegen des Kontos anzeigen und bestätigen lassen; Version und Zeitpunkt speichern, bei Änderung erneut zeigen. Den Text trägt der Betreiber ein; rechtlich prüfen lässt ihn der Betreiber.
- **Datensparsamkeit:** Pflicht sind nur Benutzername und Passwort. IP-Adressen nur für Schutz vor Missbrauch und in Protokollen, Löschung nach 7 Tagen (einstellbar).
- **Datenauskunft:** im Spiel und durch den Betreiber; eine JSON-Datei mit Konto, Figuren, Buchungen und Protokolleinträgen, ohne Hashes.
- **Konto löschen:** im Spiel (mit Passwort) und durch den Betreiber; entfernt Konto, E-Mail, Tokens und alle Figuren. Protokolle behalten höchstens eine ID ohne Namen. Auch in Sicherungen läuft die Aufbewahrung ab.

## 7. Was der Stand nach G1 dafür braucht

- `ServerCore.handle` bekommt die Verbindung als Absender mitgeteilt; nur angemeldete Verbindungen dürfen spielen. Das Token prüft der Server-Teil außerhalb von `ServerCore` beim Dienst.
- `ServerCore` trennt die Spieler schon nach ID; neu ist das Speichern je Figur durch den Server statt `GameHost.snapshot()`.
- Die Verbindung zum Dienst in eigene Klassen (`src/game/server/auth/`), nicht in `ServerCore`.
- Der Einzelspieler braucht den Dienst nicht.

## 8. Offen

1. Rollen der Verwaltung (`SERVER_VERWALTUNG.md` Abschnitt 6).
2. E-Mail-Adresse freiwillig (Vorschlag) oder Pflicht?
3. Höchstzahl der Figuren je Konto (Vorschlag 3).
4. Gehören Ansehen und Akte zur Figur (Vorschlag) oder zum Konto? Sonst entgeht man Strafen durch Figurenwechsel.
