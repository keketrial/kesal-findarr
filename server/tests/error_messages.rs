//! À part de `health.rs` : le nom du serveur de médias est commun à tout le programme, deux installations à la fois se le disputent.
mod common;
use common::*;
use serde_json::json;

// Le serveur coupe la connexion sans répondre : le message d'erreur ne doit pas montrer l'adresse, qui contient la clé.
#[tokio::test]
async fn une_cle_n_apparait_jamais_dans_un_message_d_erreur() {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut c, _)) = l.accept().await {
            use tokio::io::AsyncReadExt;
            let _ = c.read(&mut [0u8; 1024]).await;
        }
    });
    let s = start(Opts { disabled: true, config: Some(json!({ "indexer": { "url": base, "key": "CLE-INDEXEUR" }, "tmdb": { "key": "CLE-TMDB" } })), ..Default::default() }).await;
    s.state.tmdb.set_base(&base);
    for path in ["/api/search?title=Dune&type=movie&tmdbId=1&year=2021", "/api/tmdb/search?q=Dune", "/api/health?fresh=1"] {
        let r = s.get(path).await;
        let text = r.json.to_string();
        assert!(text.to_lowercase().contains("error") || r.status == 500, "{path} : une erreur est attendue : {text}");
        assert!(!text.contains("CLE-"), "{path} : {text}");
    }
}
