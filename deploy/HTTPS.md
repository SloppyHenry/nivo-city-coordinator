# Koordinator über HTTPS (Pangolin)

Ziel: Spiele und Server sprechen den Koordinator nur noch über `https://liste.nahero.de`
an. Port 24570 ist dann von außen zu.

1. **Pangolin-Oberfläche** → Ressourcen → *Neue Ressource*:
   - Typ: HTTP, Subdomain `liste`, Domain `nahero.de`
   - Ziel: Site des Servers selbst, Methode `http`, Host `127.0.0.1` (bzw. die
     Docker-Bridge `172.17.0.1`, falls Newt im Container läuft), Port `24570`
   - **Authentifizierung aus** (Spiele und Server melden sich ohne Pangolin-Login)
   - SSL an (Let's Encrypt macht Pangolin)
2. Prüfen: `curl https://liste.nahero.de/health` → `ok`
3. Port schließen, in `~/nivo-city-coordinator/deploy/.env`:
   ```
   NPL_BIND=127.0.0.1
   ```
   (Mit Ziel `172.17.0.1` stattdessen `NPL_BIND=172.17.0.1`.) Danach
   `docker compose up -d`.
4. Absender-IP: Hinter Pangolin sieht der Koordinator nur die IP des Proxys. Damit die
   Bremsen je Spieler-IP wirken, in `.env` die Proxy-IP eintragen, z. B.
   `NPL_PROXY=172.17.0.1` (welche IP ankommt, zeigt `docker logs nivo-city-koordinator`
   bzw. das Protokoll im Dashboard). Nur von dort wird `X-Forwarded-For` geglaubt.
5. Danach in `nivo-city-server` die Vorgabe `LISTENDIENST` auf
   `https://liste.nahero.de` umstellen.
