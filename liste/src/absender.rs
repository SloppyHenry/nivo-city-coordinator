//! IP des Absenders. Hinter einem Proxy (Pangolin/Traefik) zählt der letzte Eintrag aus
//! `X-Forwarded-For`, aber nur, wenn die Verbindung von einer Proxy-IP aus `NPL_PROXY`
//! (Komma-Liste) kommt. Sonst ließe sich die Bremse je IP mit einem Kopf umgehen.
use axum::extract::{ConnectInfo, FromRequestParts};
use axum::http::request::Parts;
use std::net::{IpAddr, SocketAddr};
use std::sync::OnceLock;

pub struct Absender(pub String);

fn proxys() -> &'static Vec<IpAddr> {
    static P: OnceLock<Vec<IpAddr>> = OnceLock::new();
    P.get_or_init(|| {
        std::env::var("NPL_PROXY").unwrap_or_default().split(',').filter_map(|s| s.trim().parse().ok()).collect()
    })
}

/// Absender-IP aus Verbindung und `X-Forwarded-For` (rechtester Eintrag = vom Proxy gesetzt).
pub fn ermitteln(von: IpAddr, xff: Option<&str>, proxys: &[IpAddr]) -> String {
    if proxys.contains(&von) {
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
        assert_eq!(ermitteln(proxy, Some("1.2.3.4, 5.6.7.8"), &[proxy]), "5.6.7.8");
        assert_eq!(ermitteln(fremd, Some("5.6.7.8"), &[proxy]), "8.8.8.8", "gefälschter Kopf");
        assert_eq!(ermitteln(proxy, None, &[proxy]), "172.17.0.1");
    }
}
