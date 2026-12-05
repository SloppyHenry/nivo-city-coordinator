//! Prüfungen vor jeder Anfrage an das Web-Dashboard: Absenderadresse, Host (gegen
//! DNS-Rebinding), Herkunft ändernder Anfragen, Sitzung, CSRF, frischer Code für
//! Unumkehrbares, Protokoll aller Änderungen und strenge Sicherheitsköpfe.
use super::{zugang, Betrieb, COOKIE};
use crate::{db, jetzt};
use axum::extract::{ConnectInfo, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::Json;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

/// Netz in CIDR-Schreibweise (`127.0.0.0/8`, `::1/128`; ohne Länge = genau eine Adresse).
#[derive(Debug, Clone, PartialEq)]
pub struct Netz(IpAddr, u8);

impl Netz {
    pub fn lesen(t: &str) -> Option<Netz> {
        let (a, l) = t.trim().split_once('/').unwrap_or((t.trim(), ""));
        let ip: IpAddr = a.parse().ok()?;
        let max = if ip.is_ipv4() { 32 } else { 128 };
        let l = if l.is_empty() { max } else { l.parse().ok().filter(|l| *l <= max)? };
        Some(Netz(ip, l))
    }

    pub fn liste(t: &str) -> Result<Vec<Netz>, String> {
        t.split(',')
            .filter(|s| !s.trim().is_empty())
            .map(|s| Netz::lesen(s).ok_or(format!("Netz ungültig: {s}")))
            .collect()
    }

    pub fn enthaelt(&self, ip: IpAddr) -> bool {
        match (self.0, ip.to_canonical()) {
            (IpAddr::V4(n), IpAddr::V4(i)) => {
                let m = u32::MAX.checked_shl(32 - u32::from(self.1)).unwrap_or(0);
                u32::from(n) & m == u32::from(i) & m
            }
            (IpAddr::V6(n), IpAddr::V6(i)) => {
                let m = u128::MAX.checked_shl(128 - u32::from(self.1)).unwrap_or(0);
                u128::from(n) & m == u128::from(i) & m
            }
            _ => false,
        }
    }
}

/// Rechnername ohne Port (`[::1]:8443` → `[::1]`).
fn rechner(host: &str) -> &str {
    if host.starts_with('[') {
        return host.split_once(']').map_or(host, |(a, _)| &host[..=a.len()]);
    }
    host.rsplit_once(':').map_or(host, |(h, p)| if p.bytes().all(|b| b.is_ascii_digit()) { h } else { host })
}

/// Host-Kopf erlaubt? localhost-Namen mit jedem Port (SSH-Tunnel), sonst nur `NPL_WEB_HOSTS`.
pub fn host_erlaubt(host: &str, extra: &[String]) -> bool {
    let h = rechner(host).to_ascii_lowercase();
    ["localhost", "127.0.0.1", "[::1]"].contains(&h.as_str()) || extra.iter().any(|e| e.eq_ignore_ascii_case(host))
}

/// Ändernde Anfrage aus derselben Herkunft? `Origin` muss zum Host passen,
/// `Sec-Fetch-Site` (falls vorhanden) `same-origin` sein.
pub fn herkunft_gleich(k: &HeaderMap) -> bool {
    let wert = |n: header::HeaderName| k.get(n).and_then(|v| v.to_str().ok()).unwrap_or("");
    let (host, origin) = (wert(header::HOST), wert(header::ORIGIN));
    let seite = k.get("sec-fetch-site").and_then(|v| v.to_str().ok());
    !host.is_empty()
        && (origin == format!("http://{host}") || origin == format!("https://{host}"))
        && seite.is_none_or(|s| s == "same-origin")
}

pub fn cookie(k: &HeaderMap) -> Option<String> {
    let roh = k.get(header::COOKIE)?.to_str().ok()?;
    roh.split(';').filter_map(|c| c.trim().split_once('=')).find(|(n, _)| *n == COOKIE).map(|(_, v)| v.to_string())
}

fn nein(code: StatusCode, t: &str) -> Response {
    (code, Json(serde_json::json!({"text": t}))).into_response()
}

fn aendernd(m: &Method) -> bool {
    !matches!(*m, Method::GET | Method::HEAD)
}

/// Middleware für alles: erst prüfen, dann Köpfe setzen, Änderungen protokollieren.
pub async fn wache(
    State(b): State<Arc<Betrieb>>,
    ConnectInfo(von): ConnectInfo<SocketAddr>,
    mut req: Request,
    next: Next,
) -> Response {
    let ip = von.ip().to_canonical();
    let (methode, pfad) = (req.method().clone(), req.uri().path().to_string());
    let mut antwort = match pruefen(&b, ip, &mut req) {
        Err(r) => r,
        Ok(()) => next.run(req).await,
    };
    if aendernd(&methode) && pfad.starts_with("/api/admin/") {
        let text = format!("Web-Dashboard ({ip}): {methode} {} → {}", &pfad[4..], antwort.status().as_u16());
        db::protokollieren(&db::sperre(&b.app.db), "betrieb", &text, jetzt());
    }
    koepfe(antwort.headers_mut());
    antwort
}

fn pruefen(b: &Betrieb, ip: IpAddr, req: &mut Request) -> Result<(), Response> {
    if !b.erlaubt.iter().any(|n| n.enthaelt(ip)) {
        return Err(nein(StatusCode::FORBIDDEN, "Kein Zugang von dieser Adresse."));
    }
    let k = req.headers();
    let host = k.get(header::HOST).and_then(|v| v.to_str().ok()).unwrap_or("");
    if !host_erlaubt(host, &b.hosts) {
        return Err(nein(StatusCode::MISDIRECTED_REQUEST, "Unbekannter Host."));
    }
    let aendert = aendernd(req.method());
    if aendert && !herkunft_gleich(k) {
        return Err(nein(StatusCode::FORBIDDEN, "Fremde Herkunft."));
    }
    let json =
        k.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).is_some_and(|v| v.starts_with("application/json"));
    if aendert && !json {
        return Err(nein(StatusCode::UNSUPPORTED_MEDIA_TYPE, "Nur JSON."));
    }
    let pfad = req.uri().path();
    if !pfad.starts_with("/api/") || ["/api/anmelden", "/api/zustand"].contains(&pfad) {
        return Ok(());
    }
    let sitzung = b.sitzung(k, ip).ok_or_else(|| nein(StatusCode::UNAUTHORIZED, "Bitte anmelden."))?;
    if aendert {
        let csrf = k.get("x-csrf").and_then(|v| v.to_str().ok()).unwrap_or("");
        if !super::gleich(csrf, &sitzung.csrf) {
            return Err(nein(StatusCode::FORBIDDEN, "CSRF-Prüfung fehlgeschlagen. Bitte Seite neu laden."));
        }
        if pfad.ends_with("/loeschen") && !frischer_code(b, k) {
            return Err(nein(StatusCode::FORBIDDEN, "Für Unumkehrbares bitte einen frischen Code eingeben."));
        }
    }
    req.extensions_mut().insert(sitzung);
    Ok(())
}

/// Unumkehrbares (Konto löschen) verlangt zusätzlich einen unbenutzten TOTP-Code (`X-Code`).
fn frischer_code(b: &Betrieb, k: &HeaderMap) -> bool {
    let code = k.get("x-code").and_then(|v| v.to_str().ok()).unwrap_or("");
    zugang::verbrauchen(&db::sperre(&b.app.db), code, jetzt())
}

/// Strenge Köpfe: nur eigene Dateien, kein Einbetten, nichts zwischenspeichern.
pub fn koepfe(h: &mut HeaderMap) {
    let feste = [
        (
            "content-security-policy",
            "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; font-src 'self'; connect-src 'self'; \
             form-action 'none'; base-uri 'none'; frame-ancestors 'none'",
        ),
        ("x-content-type-options", "nosniff"),
        ("x-frame-options", "DENY"),
        ("referrer-policy", "no-referrer"),
        ("cross-origin-opener-policy", "same-origin"),
        ("cross-origin-resource-policy", "same-origin"),
        ("cross-origin-embedder-policy", "require-corp"),
        ("permissions-policy", "camera=(), microphone=(), geolocation=(), usb=(), payment=(), clipboard-read=()"),
        ("strict-transport-security", "max-age=31536000"),
        ("cache-control", "no-store"),
        ("x-robots-tag", "noindex, nofollow"),
    ];
    for (n, w) in feste {
        h.insert(n, HeaderValue::from_static(w));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn netze() {
        let n = Netz::liste("127.0.0.0/8, ::1, 172.16.0.0/12").unwrap();
        let drin = |t: &str| n.iter().any(|x| x.enthaelt(t.parse().unwrap()));
        assert!(drin("127.5.0.1") && drin("::1") && drin("172.31.255.1") && drin("::ffff:127.0.0.1"));
        assert!(!drin("172.32.0.1") && !drin("8.8.8.8") && !drin("::2"));
        assert!(Netz::liste("10.0.0.0/33").is_err() && Netz::liste("kaputt").is_err());
        assert!(Netz::lesen("0.0.0.0/0").unwrap().enthaelt("1.2.3.4".parse().unwrap()));
    }

    #[test]
    fn hosts_und_herkunft() {
        let extra = vec!["betrieb.example.org".to_string()];
        for h in ["localhost:24572", "127.0.0.1:8443", "[::1]:24572", "LOCALHOST", "betrieb.example.org"] {
            assert!(host_erlaubt(h, &extra), "{h}");
        }
        for h in ["boese.example:24572", "localhost.boese.example", "127.0.0.1.nip.io:24572", ""] {
            assert!(!host_erlaubt(h, &extra), "{h}");
        }
        let mut k = HeaderMap::new();
        k.insert(header::HOST, HeaderValue::from_static("localhost:8443"));
        assert!(!herkunft_gleich(&k), "Origin fehlt");
        k.insert(header::ORIGIN, HeaderValue::from_static("http://localhost:8443"));
        assert!(herkunft_gleich(&k));
        k.insert("sec-fetch-site", HeaderValue::from_static("cross-site"));
        assert!(!herkunft_gleich(&k));
        k.insert("sec-fetch-site", HeaderValue::from_static("same-origin"));
        k.insert(header::ORIGIN, HeaderValue::from_static("http://boese.example"));
        assert!(!herkunft_gleich(&k));
    }
}
