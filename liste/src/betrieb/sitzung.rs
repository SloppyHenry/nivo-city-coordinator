//! Sitzungen des Web-Dashboards (nur im Speicher; ein Neustart meldet alle ab) und die
//! Bremse für Anmeldeversuche.
use std::collections::HashMap;
use std::net::IpAddr;

/// Ohne Anfrage endet eine Sitzung nach 15 Minuten, spätestens nach 8 Stunden.
pub const LEERLAUF: i64 = 15 * 60;
pub const HOECHSTENS: i64 = 8 * 3600;
/// Gleichzeitige Sitzungen; die älteste fällt heraus.
const MAX: usize = 5;
/// Fehlversuche je IP bzw. insgesamt im Fenster; darüber ist die Anmeldung gesperrt.
const FENSTER: i64 = 15 * 60;
const JE_IP: usize = 5;
const GESAMT: usize = 30;

#[derive(Debug, Clone, PartialEq)]
pub struct Sitzung {
    pub csrf: String,
    /// Die Sitzung gilt nur von dieser Adresse aus.
    pub ip: IpAddr,
    pub start: i64,
    pub letzte: i64,
    /// Version des Betreiberzugangs bei der Anmeldung.
    pub version: i64,
}

#[derive(Default)]
pub struct Sitzungen {
    /// SHA-256 des Cookie-Werts → Sitzung (der Wert selbst liegt nirgends).
    offen: HashMap<String, Sitzung>,
    fehl_ip: HashMap<IpAddr, Vec<i64>>,
    fehl: Vec<i64>,
}

fn zufall() -> String {
    use rand::RngCore;
    let mut b = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut b);
    hex::encode(b)
}

fn hash(token: &str) -> String {
    use sha2::Digest;
    hex::encode(sha2::Sha256::digest(token.as_bytes()))
}

impl Sitzungen {
    fn aufraeumen(&mut self, t: i64) {
        self.offen.retain(|_, s| t - s.letzte < LEERLAUF && t - s.start < HOECHSTENS);
        self.fehl.retain(|z| t - z < FENSTER);
        self.fehl_ip.retain(|_, v| {
            v.retain(|z| t - z < FENSTER);
            !v.is_empty()
        });
    }

    /// true, wenn von `ip` (oder insgesamt) gerade zu viele Fehlversuche kamen.
    pub fn gebremst(&mut self, ip: IpAddr, t: i64) -> bool {
        self.aufraeumen(t);
        self.fehl.len() >= GESAMT || self.fehl_ip.get(&ip).is_some_and(|v| v.len() >= JE_IP)
    }

    pub fn fehlschlag(&mut self, ip: IpAddr, t: i64) {
        self.fehl.push(t);
        self.fehl_ip.entry(ip).or_default().push(t);
    }

    /// Neue Sitzung; liefert (Cookie-Wert, CSRF-Token).
    pub fn neu(&mut self, ip: IpAddr, version: i64, t: i64) -> (String, String) {
        self.aufraeumen(t);
        self.fehl_ip.remove(&ip);
        while self.offen.len() >= MAX {
            let Some(k) = self.offen.iter().min_by_key(|(_, s)| s.start).map(|(k, _)| k.clone()) else { break };
            self.offen.remove(&k);
        }
        let (token, csrf) = (zufall(), zufall());
        self.offen.insert(hash(&token), Sitzung { csrf: csrf.clone(), ip, start: t, letzte: t, version });
        (token, csrf)
    }

    /// Sitzung zum Cookie, wenn sie gilt (Adresse, Zeit, Version); verlängert den Leerlauf.
    pub fn pruefen(&mut self, token: &str, ip: IpAddr, version: Option<i64>, t: i64) -> Option<Sitzung> {
        self.aufraeumen(t);
        let k = hash(token);
        let s = self.offen.get_mut(&k)?;
        if s.ip != ip || Some(s.version) != version {
            self.offen.remove(&k);
            return None;
        }
        s.letzte = t;
        Some(s.clone())
    }

    pub fn beenden(&mut self, token: &str) {
        self.offen.remove(&hash(token));
    }

    pub fn anzahl(&self) -> usize {
        self.offen.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sitzung_bindet_adresse_zeit_und_version() {
        let mut s = Sitzungen::default();
        let (a, b): (IpAddr, IpAddr) = ("127.0.0.1".parse().unwrap(), "10.0.0.2".parse().unwrap());
        let (token, csrf) = s.neu(a, 1, 1000);
        assert_eq!(s.pruefen(&token, a, Some(1), 1000 + LEERLAUF - 1).unwrap().csrf, csrf);
        assert!(s.pruefen("falsch", a, Some(1), 1000).is_none());
        assert!(s.pruefen(&token, a, Some(2), 1000).is_none(), "Zugang neu eingerichtet");
        let (token, _) = s.neu(a, 1, 2000);
        assert!(s.pruefen(&token, b, Some(1), 2000).is_none(), "andere Adresse");
        assert!(s.pruefen(&token, a, Some(1), 2000).is_none(), "nach fremder Adresse verworfen");
        let (token, _) = s.neu(a, 1, 3000);
        assert!(s.pruefen(&token, a, Some(1), 3000 + LEERLAUF).is_none(), "Leerlauf");
        let (token, _) = s.neu(a, 1, 10_000);
        let mut t = 10_000;
        while t < 10_000 + HOECHSTENS - 600 {
            t += 600;
            assert!(s.pruefen(&token, a, Some(1), t).is_some());
        }
        assert!(s.pruefen(&token, a, Some(1), 10_000 + HOECHSTENS).is_none(), "Höchstdauer");
        for i in 0..7 {
            s.neu(a, 1, 20_000 + i);
        }
        assert_eq!(s.anzahl(), MAX);
    }

    #[test]
    fn bremse_je_adresse_und_gesamt() {
        let mut s = Sitzungen::default();
        let a: IpAddr = "127.0.0.1".parse().unwrap();
        for _ in 0..JE_IP {
            assert!(!s.gebremst(a, 0));
            s.fehlschlag(a, 0);
        }
        assert!(s.gebremst(a, 0));
        assert!(!s.gebremst(a, FENSTER), "Fenster vorbei");
        for i in 0..GESAMT {
            s.fehlschlag(format!("10.0.0.{i}").parse().unwrap(), FENSTER);
        }
        assert!(s.gebremst("10.9.9.9".parse().unwrap(), FENSTER), "gesamt gesperrt");
    }
}
