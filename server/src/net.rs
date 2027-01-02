//! Adresse réelle du client (derrière un proxy ou un tunnel) et décisions « réseau local ».
use crate::auth::{is_private_ip, Ctx, PROXY_HEADERS};
use axum::http::HeaderMap;
use std::net::{IpAddr, SocketAddr};

/// TRUST_PROXY : nombre de proxys devant l'appli, ou une liste d'adresses / plages (loopback, 10.0.0.0/8…). `true` vaut 1 : croire tout
/// X-Forwarded-For, comme avant, laissait le visiteur écrire lui-même son adresse, et donc en changer à chaque essai de mot de passe.
#[derive(Clone, Debug)]
pub enum Trust {
    None,
    Hops(usize),
    List(Vec<String>),
}

impl Trust {
    pub fn from_env(v: Option<String>) -> Trust {
        match v.as_deref().map(str::trim) {
            None | Some("") | Some("false") => Trust::None,
            Some("true") => Trust::Hops(1),
            Some(n) if n.chars().all(|c| c.is_ascii_digit()) => n.parse().map(Trust::Hops).unwrap_or(Trust::None),
            Some(list) => Trust::List(list.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()),
        }
    }

    fn trusts(&self, addr: &str, hop: usize) -> bool {
        match self {
            Trust::None => false,
            Trust::Hops(n) => hop < *n,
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
    let local = is_private_ip(&socket) && is_private_ip(&ip) && !PROXY_HEADERS.iter().any(|h| headers.contains_key(*h)) && local_name(&host_of(headers));
    let secure = headers.get("x-forwarded-proto").and_then(|v| v.to_str().ok()).map(|v| v.split(',').next().unwrap_or("").trim() == "https").unwrap_or(false);
    Ctx { ip, local, secure }
}

fn header<'a>(h: &'a HeaderMap, name: &str) -> Option<&'a str> {
    h.get(name).and_then(|v| v.to_str().ok()).map(str::trim).filter(|v| !v.is_empty())
}

/// Nom par lequel le navigateur a joint l'appli, sans le port, en minuscules (vide s'il n'est pas dit).
pub fn host_of(h: &HeaderMap) -> String {
    bare_host(header(h, "host").unwrap_or(""))
}

fn bare_host(host: &str) -> String {
    let host = host.trim().to_lowercase();
    match host.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or("").to_string(),
        None => host.split(':').next().unwrap_or("").trim_end_matches('.').to_string(),
    }
}

/// Une adresse IP, « localhost », un nom sans point (conteneur, machine) ou une terminaison réservée aux réseaux privés : aucun site
/// d'Internet ne peut s'appeler ainsi. Un nom public peut, lui, être dirigé par son propriétaire vers une adresse du réseau de la maison
/// pendant que la page est ouverte (« DNS rebinding ») : la page se ferait alors passer pour l'appli.
pub fn local_name(host: &str) -> bool {
    const PRIVATE: [&str; 9] = [".localhost", ".local", ".lan", ".home", ".home.arpa", ".internal", ".intranet", ".localdomain", ".private"];
    host.is_empty() || host.parse::<IpAddr>().is_ok() || !host.contains('.') || PRIVATE.iter().any(|s| host.ends_with(s))
}

/// Cette action vient-elle bien de la page de l'appli ? Le cookie de session part aussi avec les requêtes d'une autre page de la même
/// machine ou du même domaine (un port ou un sous-domaine différent) : il ne prouve donc rien à lui seul.
/// Un programme (curl, assistant IA…) n'a ni `Sec-Fetch-Site` ni `Origin` : il passe, il ne porte le cookie de personne à son insu.
pub fn own_page(h: &HeaderMap) -> bool {
    if let Some(site) = header(h, "sec-fetch-site") {
        return matches!(site, "same-origin" | "none");
    }
    let Some(origin) = header(h, "origin") else { return true };
    // En http, le navigateur n'envoie pas Sec-Fetch-Site. Un autre site ne peut joindre ni cet en-tête ni du JSON sans demander
    // d'abord la permission (requête OPTIONS), que l'appli ne donne jamais.
    if header(h, "x-findarr").is_some() || header(h, "content-type").is_some_and(|c| c.to_lowercase().starts_with("application/json")) {
        return true;
    }
    let origin = origin.split_once("://").map_or("", |(_, o)| o).to_lowercase();
    !origin.is_empty() && ["host", "x-forwarded-host"].iter().filter_map(|n| header(h, n)).any(|v| v.to_lowercase() == origin)
}

/// Pour compter les essais : l'adresse, ou en IPv6 le réseau entier (/64), dont un seul abonné a toutes les adresses.
pub fn attempt_key(ip: &str) -> String {
    match ip.parse::<IpAddr>().map(|a| a.to_canonical()) {
        Ok(IpAddr::V4(v)) => v.to_string(),
        Ok(IpAddr::V6(v)) => {
            let s = v.segments();
            format!("{:x}:{:x}:{:x}:{:x}::/64", s[0], s[1], s[2], s[3])
        }
        Err(_) => "?".into(),
    }
}
