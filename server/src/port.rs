//! Port d'écoute. Avec Docker (ou la variable PORT), il est imposé de l'extérieur ; sinon il se choisit dans l'interface.
use crate::i18n::tf;
use crate::state::AppState;
use serde_json::json;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::net::TcpListener;

pub const DEFAULT: u16 = 3085;

#[derive(Default)]
pub struct Port {
    /// Peut être changé dans l'interface.
    pub editable: bool,
    pub current: u16,
    /// Ports sur lesquels l'appli répond déjà depuis son démarrage.
    open: Vec<u16>,
}

/// Toutes les adresses de la machine, IPv6 et IPv4. (Sous Windows une écoute IPv6 n'accepte pas l'IPv4 : IPv4 seul.)
async fn listen(port: u16) -> std::io::Result<TcpListener> {
    if !cfg!(windows) {
        if let Ok(l) = TcpListener::bind(SocketAddr::from(([0u16; 8], port))).await {
            return Ok(l);
        }
    }
    TcpListener::bind(SocketAddr::from(([0, 0, 0, 0], port))).await
}

/// Dans un conteneur, où « localhost » n'est pas la machine (l'image Docker pose IN_DOCKER ; sinon, les marques de Docker et de Podman).
pub fn in_docker() -> bool {
    std::env::var_os("IN_DOCKER").is_some() || ["/.dockerenv", "/run/.containerenv"].iter().any(|f| std::path::Path::new(f).exists())
}

impl AppState {
    /// Ouvre le port de démarrage : PORT, sinon celui des réglages, sinon 3085 (ou un des suivants s'il est pris et que personne ne l'a choisi).
    pub async fn open_port(&self) -> Result<TcpListener, String> {
        let forced = std::env::var("PORT").ok().and_then(|p| p.trim().parse::<u16>().ok());
        let saved = self.config.read().unwrap()["port"].as_u64().and_then(|p| u16::try_from(p).ok()).filter(|p| *p > 0);
        let first = forced.or(saved).unwrap_or(DEFAULT);
        let tries = if forced.or(saved).is_some() { 1 } else { 10 };
        let mut why = String::new();
        for port in first..first.saturating_add(tries) {
            match listen(port).await {
                Ok(l) => {
                    *self.port.lock().unwrap() = Port { editable: forced.is_none(), current: port, open: vec![port] };
                    return Ok(l);
                }
                Err(e) => why = e.to_string(),
            }
        }
        Err(tf("Le port {port} n'est pas disponible : {msg}", &[("port", &first), ("msg", &why)]))
    }

    /// Passe sur un autre port sans redémarrer. L'ancien répond encore jusqu'au prochain démarrage : la page ouverte peut suivre.
    pub async fn change_port(self: &Arc<Self>, port: u16) -> Result<(), String> {
        let known = {
            let p = self.port.lock().unwrap();
            if !p.editable {
                return Err(crate::i18n::t("Le port est fixé par l'installation (Docker ou variable PORT)."));
            }
            p.open.contains(&port)
        };
        let listener = if known { None } else { Some(listen(port).await.map_err(|e| tf("Le port {port} n'est pas disponible : {msg}", &[("port", &port), ("msg", &e)]))?) };
        self.config.write().unwrap()["port"] = json!(port);
        self.save_config().map_err(|e| tf("Écriture impossible : {msg}", &[("msg", &e)]))?;
        {
            let mut p = self.port.lock().unwrap();
            p.current = port;
            if listener.is_some() {
                p.open.push(port);
            }
        }
        if let Some(l) = listener {
            let app = crate::routes::router(self.clone()).into_make_service_with_connect_info::<SocketAddr>();
            tokio::spawn(async move {
                let _ = axum::serve(l, app).await;
            });
        }
        Ok(())
    }
}
