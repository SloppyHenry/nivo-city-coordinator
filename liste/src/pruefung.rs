//! Echtheit gemeldeter Adressen: Der Koordinator baut selbst eine WebSocket-Verbindung zur
//! gemeldeten Adresse auf und stellt eine `auskunft`-Anfrage. Erst wenn dort ein Nivo City-
//! Server antwortet, erscheint der Eintrag in der Liste. So lassen sich keine fremden
//! Adressen (z. B. eines anderen Servers oder einer Website) in die Liste schmuggeln.
//!
//! Gegen Missbrauch als Sprungbrett (SSRF): Nur öffentliche IPs werden angesprochen, die
//! Verbindung geht an genau die aufgelöste IP, und alles ist zeitlich begrenzt.
use crate::{jetzt, Geteilt};
use futures_util::{SinkExt, StreamExt};
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;
use tokio_tungstenite::tungstenite::Message;

/// Eine geprüfte Adresse gilt so lange, dann wird erneut gefragt.
pub const GUELTIG: i64 = 600;
const ZEIT: Duration = Duration::from_secs(5);
const ANFRAGE: &str = r#"{"typ":"auskunft","anfrage_id":1,"spieler_id":"koordinator"}"#;

/// Öffentliche Unicast-Adresse? (Kein Loopback, privat, Link-Local, CGNAT, ULA, Multicast …)
pub fn oeffentlich(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            let o = v.octets();
            !(v.is_private()
                || v.is_loopback()
                || v.is_link_local()
                || v.is_unspecified()
                || v.is_broadcast()
                || v.is_multicast()
                || v.is_documentation()
                || o[0] == 0
                || (o[0] == 100 && (64..128).contains(&o[1]))
                || (o[0] == 192 && o[1] == 0 && o[2] == 0)
                || (o[0] == 198 && (18..20).contains(&o[1]))
                || o[0] >= 240)
        }
        IpAddr::V6(v) => {
            if let Some(v4) = v.to_ipv4_mapped() {
                return oeffentlich(IpAddr::V4(v4));
            }
            let s = v.segments();
            !(v.is_loopback()
                || v.is_unspecified()
                || v.is_multicast()
                || (s[0] & 0xfe00) == 0xfc00
                || (s[0] & 0xffc0) == 0xfe80
                || s[0] == 0x2001 && s[1] == 0x0db8)
        }
    }
}

/// Host und Port aus `ws://host:port/...` bzw. `wss://...`.
fn ziel(adresse: &str) -> Option<(String, u16)> {
    let (rest, standard) =
        adresse.strip_prefix("wss://").map(|r| (r, 443)).or_else(|| adresse.strip_prefix("ws://").map(|r| (r, 80)))?;
    let hostport = rest.split(['/', '?', '#']).next()?;
    if hostport.contains('@') {
        return None;
    }
    if let Some(v6) = hostport.strip_prefix('[') {
        let (h, p) = v6.split_once(']')?;
        let port = p.strip_prefix(':').map_or(Some(standard), |p| p.parse().ok())?;
        return Some((h.to_string(), port));
    }
    match hostport.rsplit_once(':') {
        Some((h, p)) => Some((h.to_string(), p.parse().ok()?)),
        None => Some((hostport.to_string(), standard)),
    }
}

/// Fragt den Server unter `adresse`; Ok, wenn ein Nivo-City-Server antwortet.
/// `privat`: auch private IPs erlauben (nur für Tests/LAN-Betrieb).
pub async fn pruefen(adresse: &str, privat: bool) -> Result<(), String> {
    let (host, port) = ziel(adresse).ok_or("Adresse unlesbar")?;
    let ips: Vec<SocketAddr> = tokio::time::timeout(ZEIT, tokio::net::lookup_host((host.as_str(), port)))
        .await
        .map_err(|_| "DNS: Zeit abgelaufen")?
        .map_err(|e| format!("DNS: {e}"))?
        .collect();
    let ip = ips.into_iter().next().ok_or("DNS: keine Adresse")?;
    if !privat && !oeffentlich(ip.ip()) {
        return Err(format!("{} ist keine öffentliche Adresse", ip.ip()));
    }
    let ablauf = async {
        let tcp = tokio::net::TcpStream::connect(ip).await.map_err(|e| format!("Verbindung: {e}"))?;
        let (mut ws, _) =
            tokio_tungstenite::client_async_tls(adresse, tcp).await.map_err(|e| format!("WebSocket: {e}"))?;
        ws.send(Message::text(ANFRAGE)).await.map_err(|e| format!("Senden: {e}"))?;
        while let Some(m) = ws.next().await {
            let Ok(Message::Text(t)) = m else { continue };
            let v: serde_json::Value = serde_json::from_str(&t).unwrap_or_default();
            if v["typ"] == "auskunft_antwort" && v["anfrage_id"] == 1 {
                let _ = ws.close(None).await;
                return Ok(());
            }
        }
        Err("keine Auskunft erhalten".to_string())
    };
    tokio::time::timeout(ZEIT * 2, ablauf).await.map_err(|_| "Zeit abgelaufen".to_string())?
}

/// Prüft regelmäßig alle gemeldeten, noch nicht (oder nicht mehr) geprüften Adressen.
pub async fn schleife(l: Geteilt, privat: bool, protokoll: impl Fn(&str) + Send + 'static) {
    loop {
        let offen = l.lock().unwrap_or_else(|e| e.into_inner()).zu_pruefen(jetzt());
        for adresse in offen {
            let ergebnis = pruefen(&adresse, privat).await;
            let mut g = l.lock().unwrap_or_else(|e| e.into_inner());
            match ergebnis {
                Ok(()) => g.geprueft(&adresse, jetzt()),
                Err(e) => {
                    if g.fehlgeschlagen(&adresse, jetzt()) {
                        protokoll(&format!("{adresse}: Prüfung fehlgeschlagen ({e})"));
                    }
                }
            }
        }
        tokio::time::sleep(Duration::from_secs(10)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nur_oeffentliche_ips() {
        for ip in [
            "127.0.0.1",
            "10.1.2.3",
            "192.168.178.10",
            "100.64.0.1",
            "169.254.1.1",
            "::1",
            "fd00::1",
            "fe80::1",
            "::ffff:10.0.0.1",
            "0.0.0.0",
        ] {
            assert!(!oeffentlich(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["1.1.1.1", "85.214.1.2", "2a01:4f8::1"] {
            assert!(oeffentlich(ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn ziele() {
        assert_eq!(ziel("wss://a.example.org"), Some(("a.example.org".into(), 443)));
        assert_eq!(ziel("ws://a.example.org:24600/x"), Some(("a.example.org".into(), 24600)));
        assert_eq!(ziel("ws://[2a01::1]:9"), Some(("2a01::1".into(), 9)));
        assert_eq!(ziel("ws://user@intern:80"), None);
        assert_eq!(ziel("http://x"), None);
    }

    #[tokio::test]
    async fn private_ziele_abgelehnt() {
        assert!(pruefen("ws://127.0.0.1:1", false).await.unwrap_err().contains("keine öffentliche"));
    }
}
