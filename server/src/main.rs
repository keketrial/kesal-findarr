// Windows : pas de fenêtre noire, l'appli vit près de l'horloge.
#![cfg_attr(windows, windows_subsystem = "windows")]
use kesal_findarr::i18n::tf;
use std::net::SocketAddr;

fn main() {
    dotenvy::dotenv().ok();
    #[cfg(windows)]
    {
        use kesal_findarr::win;
        win::prepare();
        match std::env::args().nth(1).as_deref() {
            Some("mcp") => {}
            Some("stop") => return win::stop(),
            arg => {
                if win::already_running(arg != Some("--background")) {
                    return;
                }
                win::log_to_file();
            }
        }
    }
    tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("démarrage").block_on(run());
}

/// Démarrage impossible : dit pourquoi (dans une fenêtre sous Windows) et quitte.
fn fail(why: &str) -> ! {
    eprintln!("❌ {why}");
    #[cfg(windows)]
    kesal_findarr::win::error_box(why);
    std::process::exit(1);
}

async fn run() {
    // `kesal-findarr mcp` : serveur MCP (stdio) pour un assistant IA ; il relaie vers l'application déjà lancée.
    if std::env::args().nth(1).as_deref() == Some("mcp") {
        if let Err(e) = kesal_findarr::mcp::run().await {
            eprintln!("[mcp] {e}");
            std::process::exit(1);
        }
        return;
    }
    let state = match kesal_findarr::from_env() {
        Ok(s) => s,
        Err(e) => fail(&e),
    };
    // Le port d'abord : s'il est pris, rien ne démarre.
    let listener = match state.open_port().await {
        Ok(l) => l,
        Err(e) => fail(&e),
    };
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
    // Séries suivies « à jour » : un nouvel épisode les remet en recherche, même si personne n'ouvre la page d'accueil.
    {
        let s = state.clone();
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(30)).await;
            loop {
                s.alerts().wake_finished().await;
                tokio::time::sleep(std::time::Duration::from_secs(3 * 3600)).await;
            }
        });
    }
    // Séries de la bibliothèque : une fois par jour, a-t-on raté une nouvelle saison ? (le rythme est gardé d'un démarrage à l'autre)
    {
        let s = state.clone();
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(150)).await;
            loop {
                if s.seasons.due() {
                    s.look_for_seasons().await;
                }
                tokio::time::sleep(std::time::Duration::from_secs(10 * 60)).await;
            }
        });
    }
    kesal_findarr::rangement::init(&state).await;
    let app = kesal_findarr::routes::router(state.clone()).into_make_service_with_connect_info::<SocketAddr>();
    let port = state.port.lock().unwrap().current;
    println!("{}", tf("Démarré sur le port {port}", &[("port", &port)]));
    if state.auth.disabled {
        println!("{}", tf("⚠️  AUTH=off : l'interface n'est protégée par aucun mot de passe.", &[]));
    } else if !state.auth.is_set_up() {
        println!("{}", tf("🔐 Premier lancement : ouvrez l'interface pour choisir votre mot de passe. Depuis un autre réseau que le vôtre (Internet, proxy), saisissez ce code d'installation : {code}", &[("code", &state.auth.setup_code)]));
    }
    // `docker stop` envoie SIGTERM (Ctrl+C : SIGINT) et coupe de force après 10 s : les réponses en cours ont 3 s pour finir, puis on laisse
    // 5 s au rangement pour terminer ce qu'il écrit (une copie plus longue est abandonnée ; l'original n'est jamais touché).
    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
    let server = axum::serve(listener, app).with_graceful_shutdown(async move {
        let _ = rx.await;
    });
    let quit = std::sync::Arc::new(tokio::sync::Notify::new()); // « Quitter » (Windows)
    #[cfg(windows)]
    {
        use kesal_findarr::win;
        let s = state.clone();
        let url = move || format!("http://localhost:{}/", s.port.lock().unwrap().current);
        if std::env::args().nth(1).as_deref() != Some("--background") {
            win::open_browser(&url());
        }
        win::tray(url, quit.clone());
    }
    let stop = async move {
        #[cfg(unix)]
        let term = async {
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("signal d'arrêt").recv().await;
        };
        #[cfg(not(unix))]
        let term = std::future::pending::<()>();
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = term => {}
            _ = quit.notified() => {}
        }
        let _ = tx.send(());
        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    };
    tokio::select! {
        r = async { server.await } => r.expect("serveur"),
        _ = stop => {}
    }
    if let Some(rg) = state.rangement.get() {
        let _ = tokio::time::timeout(std::time::Duration::from_secs(5), rg.gate.acquire()).await;
    }
    #[cfg(windows)]
    kesal_findarr::win::remove_icon();
    std::process::exit(0);
}
