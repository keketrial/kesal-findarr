use kesal_findarr::i18n::tf;
use std::net::SocketAddr;

#[tokio::main]
async fn main() {
    dotenvy::dotenv().ok();
    // `kesal-findarr mcp` : serveur MCP (stdio) pour un assistant IA ; il relaie vers l'application déjà lancée.
    if std::env::args().nth(1).as_deref() == Some("mcp") {
        if let Err(e) = kesal_findarr::mcp::run().await {
            eprintln!("[mcp] {e}");
            std::process::exit(1);
        }
        return;
    }
    let state = kesal_findarr::from_env();
    state.watcher().start();
    // Demandes des invités : celles dont le titre est arrivé sur Plex/Jellyfin sont fermées toutes seules, même sans ouvrir l'onglet.
    {
        let s = state.clone();
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(90)).await;
            loop {
                s.requests.sweep_due(0);
                s.sweep_requests().await;
                tokio::time::sleep(std::time::Duration::from_secs(10 * 60)).await;
            }
        });
    }
    kesal_findarr::rangement::init(&state).await;
    let app = kesal_findarr::routes::router(state.clone()).into_make_service_with_connect_info::<SocketAddr>();
    let port: u16 = std::env::var("PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(3085);
    let listener = match tokio::net::TcpListener::bind(SocketAddr::from(([0u16; 8], port))).await {
        Ok(l) => l,
        Err(_) => tokio::net::TcpListener::bind(SocketAddr::from(([0, 0, 0, 0], port))).await.expect("port indisponible"),
    };
    println!("{}", tf("Démarré sur le port {port}", &[("port", &port)]));
    if state.auth.disabled {
        println!("{}", tf("⚠️  AUTH=off : l'interface n'est protégée par aucun mot de passe.", &[]));
    } else if !state.auth.is_set_up() {
        println!("{}", tf("🔐 Premier lancement : ouvrez l'interface pour choisir votre mot de passe. Depuis un autre réseau que le vôtre (Internet, proxy), saisissez ce code d'installation : {code}", &[("code", &state.auth.setup_code)]));
    }
    let shutdown = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    axum::serve(listener, app).with_graceful_shutdown(shutdown).await.expect("serveur");
}
