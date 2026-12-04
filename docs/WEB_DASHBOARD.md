# Web-Dashboard des Koordinators

Das Web-Dashboard kann dasselbe wie das Terminal-Dashboard:

- **Übersicht:** Zahlen und Verlauf der letzten 24 Stunden.
- **Server:** gemeldete Server, gesperrte Server und IDs, Sperren und Entsperren.
- **Server-IDs:** Code, online, Wege direkt/Relay, Relay-Bytes, Sperren.
- **Konten:** suchen, sperren, entsperren, löschen.
- **Protokoll.**
- **Version & Sicherung:** neueste Version mit Hinweis setzen, jetzt sichern.

Code: `liste/src/betrieb/`, Oberfläche: `liste/web/betrieb/` (wird ins Programm eingebaut).

## Einrichten

```bash
docker exec -it nivo-city-koordinator npv-liste betreiber
```

1. QR-Code mit einer Authenticator-App scannen (oder das Geheimnis eintippen).
2. Den aktuellen Code eingeben. Erst wenn er passt, wird gespeichert.
3. Das Programm erzeugt das Passwort (24 Zeichen) selbst und zeigt es **nur einmal**. Gut aufbewahren.

Ein neuer Aufruf erzeugt neues Passwort und neues TOTP-Geheimnis und beendet alle offenen Sitzungen. `npv-liste betreiber aus` schaltet den Web-Zugang ganz ab.

## Öffnen

Der Port ist nur auf `127.0.0.1` des Servers gebunden. Zugang über einen SSH-Tunnel:

```bash
ssh -L 24572:127.0.0.1:24572 <server>
```

Danach `http://localhost:24572` im Browser öffnen (Firefox oder Chrome; Safari nimmt `Secure`-Cookies über `http://localhost` nicht zuverlässig an).

## Schutzmaßnahmen

| Schicht | Umsetzung |
|---|---|
| Erreichbarkeit | `NPL_WEB` ist ohne Angabe aus. Im Docker-Setup nur `127.0.0.1` des Hosts; zusätzlich Netzliste `NPL_WEB_ERLAUBT` (Standard im Programm: nur Loopback). Kein `X-Forwarded-For`: Es zählt die echte Gegenstelle. |
| DNS-Rebinding | Der `Host`-Kopf muss `localhost`, `127.0.0.1` oder `[::1]` sein (jeder Port, wegen SSH-Tunnel) oder in `NPL_WEB_HOSTS` stehen, sonst 421. |
| Anmeldung | Erzeugtes Passwort (Argon2id, 64 MiB, 3 Durchgänge) **und** TOTP-Code. Beides falsch oder eins falsch: dieselbe Antwort. Jeder TOTP-Code gilt nur einmal (Schritt wird gespeichert). Zugangsdaten liegen in der mit `NPL_DB_SCHLUESSEL` verschlüsselten Datenbank. |
| Bremse | 5 Fehlversuche je IP oder 30 insgesamt in 15 Minuten sperren die Anmeldung, auch mit richtigen Daten. |
| Sitzung | Cookie `__Host-nivo_betrieb` (`Secure`, `HttpOnly`, `SameSite=Strict`, ohne `Max-Age`), 256 Bit Zufall. Der Server speichert nur den SHA-256. An die IP gebunden, 15 Minuten Leerlauf, höchstens 8 Stunden, höchstens 5 Sitzungen. Sitzungen liegen nur im Speicher: Ein Neustart meldet alle ab. |
| CSRF | Jede ändernde Anfrage braucht: `Origin` gleich dem Host, `Sec-Fetch-Site: same-origin` (falls gesendet), `Content-Type: application/json` und den Sitzungs-Kopf `X-CSRF` (Vergleich in konstanter Zeit). |
| Unumkehrbares | Konto löschen verlangt zusätzlich einen frischen, unbenutzten TOTP-Code (`X-Code`). |
| Protokoll | Jede Anmeldung, Abmeldung, jeder Fehlversuch und jede Änderung landet mit IP und Ergebnis im Protokoll (Art `betrieb`). |
| Browser | CSP `default-src 'none'`, Skripte und Stile nur aus eigenen Dateien, kein Inline-Code, `frame-ancestors 'none'`, `form-action 'none'`, COOP/CORP/COEP, `nosniff`, `no-referrer`, `no-store`. Die Oberfläche setzt alle Texte per `textContent` (kein `innerHTML`). |
| Umfang | Nur fest eingebaute Dateien, keine Dateizugriffe auf Pfade aus Anfragen, Anfragen höchstens 16 KiB. |

## Umgebung

| Variable | Standard | Zweck |
|---|---|---|
| `NPL_WEB` | aus (Docker: `0.0.0.0:24572`) | Adresse des Web-Dashboards |
| `NPL_WEB_ERLAUBT` | `127.0.0.0/8,::1/128` (Docker: zusätzlich `172.16.0.0/12`) | Netze, die überhaupt eine Antwort bekommen |
| `NPL_WEB_HOSTS` | leer | weitere erlaubte `Host`-Köpfe, etwa hinter einem eigenen HTTPS-Proxy |
| `NPL_WEB_PORT` | `24572` | Port auf `127.0.0.1` des Hosts (Docker) |

Nicht vorgesehen: das Dashboard öffentlich ins Internet zu stellen. Wer es trotzdem hinter einen HTTPS-Proxy legt, setzt `NPL_WEB_HOSTS` auf den Namen und `NPL_WEB_ERLAUBT` auf die Adresse des Proxys. Die Bremse zählt dann alle Versuche als eine IP.
