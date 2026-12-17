//! Adresse réelle du client (derrière un proxy ou un tunnel) et décisions « réseau local ».
use crate::auth::{is_private_ip, Ctx, PROXY_HEADERS};
use axum::http::HeaderMap;
use std::net::{IpAddr, SocketAddr};

/// TRUST_PROXY : nombre de proxys devant l'appli, `true`, ou une liste d'adresses / plages (loopback, 10.0.0.0/8…).
#[derive(Clone, Debug)]
pub enum Trust {
    None,
    Hops(usize),
    All,
    List(Vec<String>),
}

impl Trust {
    pub fn from_env(v: Option<String>) -> Trust {
        match v.as_deref().map(str::trim) {
            None | Some("") | Some("false") => Trust::None,
            Some("true") => Trust::All,
            Some(n) if n.chars().all(|c| c.is_ascii_digit()) => n.parse().map(Trust::Hops).unwrap_or(Trust::None),
            Some(list) => Trust::List(list.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()),
        }
    }

    fn trusts(&self, addr: &str, hop: usize) -> bool {
        match self {
            Trust::None => false,
            Trust::Hops(n) => hop < *n,
            Trust::All => true,
            Trust::List(list) => list.iter().any(|entry| matches_entry(entry, addr)),
        }
    }
}

fn canonical(ip: &str) -> String {
    ip.trim().parse::<IpAddr>().map(|a| a.to_canonical().to_string()).unwrap_or_else(|_| ip.trim().to_string())
}

fn matches_entry(entry: &str, addr: &str) -> bool {
    let Ok(ip) = addr.parse::<IpAddr>() else { return false };
    let ip = ip.to_canonical();
    match entry {
        "loopback" => return ip.is_loopback(),
        "linklocal" => return is_private_ip(&ip.to_string()) && !ip.is_loopback() && matches!(ip, IpAddr::V4(v) if v.octets()[0] == 169) || matches!(ip, IpAddr::V6(v) if (v.segments()[0] & 0xffc0) == 0xfe80),
        "uniquelocal" => return is_private_ip(&ip.to_string()) && !ip.is_loopback() && !matches!(ip, IpAddr::V4(v) if v.octets()[0] == 169),
        _ => {}
    }
    let (net, bits) = match entry.split_once('/') {
        Some((n, b)) => (n, b.parse::<u32>().ok()),
        None => (entry, None),
    };
    let Ok(net_ip) = net.parse::<IpAddr>() else { return false };
    let net_ip = net_ip.to_canonical();
    match (ip, net_ip) {
        (IpAddr::V4(a), IpAddr::V4(b)) => {
            let bits = bits.unwrap_or(32).min(32);
            let mask = if bits == 0 { 0 } else { u32::MAX << (32 - bits) };
            u32::from(a) & mask == u32::from(b) & mask
        }
        (IpAddr::V6(a), IpAddr::V6(b)) => {
            let bits = bits.unwrap_or(128).min(128);
            let mask = if bits == 0 { 0 } else { u128::MAX << (128 - bits) };
            u128::from(a) & mask == u128::from(b) & mask
        }
        _ => false,
    }
}

/// Comme `req.ip` d'Express : l'adresse de la connexion, ou celle lue dans X-Forwarded-For si le proxy est de confiance.
pub fn client_ip(trust: &Trust, headers: &HeaderMap, peer: &SocketAddr) -> String {
    let mut addrs: Vec<String> = vec![canonical(&peer.ip().to_string())];
    let xff = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok()).unwrap_or("");
    addrs.extend(xff.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()).rev().map(canonical));
    let mut i = 0;
    while i + 1 < addrs.len() && trust.trusts(&addrs[i], i) {
        i += 1;
    }
    addrs[i].clone()
}

pub fn context(trust: &Trust, headers: &HeaderMap, peer: &SocketAddr) -> Ctx {
    let ip = client_ip(trust, headers, peer);
    let socket = canonical(&peer.ip().to_string());
    let local = is_private_ip(&socket) && is_private_ip(&ip) && !PROXY_HEADERS.iter().any(|h| headers.contains_key(*h));
    let secure = headers.get("x-forwarded-proto").and_then(|v| v.to_str().ok()).map(|v| v.split(',').next().unwrap_or("").trim() == "https").unwrap_or(false);
    Ctx { ip, local, secure }
}
