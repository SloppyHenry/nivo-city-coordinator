//! IP des Absenders. Hinter einem Proxy (Pangolin/Traefik) zählt der letzte Eintrag aus
//! `X-Forwarded-For`, aber nur, wenn die Verbindung von einer Proxy-IP aus `NPL_PROXY`
//! (Komma-Liste aus IPs oder Netzen wie `172.16.0.0/12`, für Proxys in Containern mit
//! wechselnder IP) kommt. Sonst ließe sich die Bremse je IP mit einem Kopf umgehen.
use crate::betrieb::wache::Netz;
use axum::extract::{ConnectInfo, FromRequestParts};
use axum::http::request::Parts;
use std::net::{IpAddr, SocketAddr};
use std::sync::OnceLock;

pub struct Absender(pub String);

fn proxys() -> &'static Vec<Netz> {
    static P: OnceLock<Vec<Netz>> = OnceLock::new();
    P.get_or_init(|| std::env::var("NPL_PROXY").unwrap_or_default().split(',').filter_map(Netz::lesen).collect())
}

/// Absender-IP aus Verbindung und `X-Forwarded-For` (rechtester Eintrag = vom Proxy gesetzt).
pub fn ermitteln(von: IpAddr, xff: Option<&str>, proxys: &[Netz]) -> String {
    if proxys.iter().any(|n| n.enthaelt(von)) {
        if let Some(ip) = xff.and_then(|h| h.rsplit(',').next()).and_then(|s| s.trim().parse::<IpAddr>().ok()) {
            return ip.to_string();
        }
    }
    von.to_string()
}

impl<S: Send + Sync> FromRequestParts<S> for Absender {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(p: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        let von = p.extensions.get::<ConnectInfo<SocketAddr>>().map_or(IpAddr::from([0, 0, 0, 0]), |c| c.0.ip());
        let xff = p.headers.get("x-forwarded-for").and_then(|h| h.to_str().ok());
        Ok(Absender(ermitteln(von, xff, proxys())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nur_vom_proxy_vertraut() {
        let proxy: IpAddr = "172.17.0.1".parse().unwrap();
        let fremd: IpAddr = "8.8.8.8".parse().unwrap();
        let liste = Netz::liste("172.17.0.1").unwrap();
        assert_eq!(ermitteln(proxy, Some("1.2.3.4, 5.6.7.8"), &liste), "5.6.7.8");
        assert_eq!(ermitteln(fremd, Some("5.6.7.8"), &liste), "8.8.8.8", "gefälschter Kopf");
        assert_eq!(ermitteln(proxy, None, &liste), "172.17.0.1");
        let netz = Netz::liste("172.16.0.0/12").unwrap();
        assert_eq!(ermitteln("172.18.0.5".parse().unwrap(), Some("5.6.7.8"), &netz), "5.6.7.8", "Netz");
    }
}
