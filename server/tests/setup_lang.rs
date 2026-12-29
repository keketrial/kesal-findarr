// Dans un fichier à part : la langue est commune à tout le programme, donc à tous les tests d'un même fichier.
mod common;
use common::*;
use serde_json::json;

#[tokio::test]
async fn langue_du_premier_lancement_et_versions_preferees() {
    // l'anglais : pas de préférence pour les versions françaises ; un choix déjà fait (variable d'environnement) est gardé
    for (lang, before, want) in [("fr", json!({}), json!(null)), ("en", json!({ "lang": "fr" }), json!("any")), ("en", json!({ "lang": "fr", "releaseLang": "vostfr" }), json!("vostfr"))] {
        let s = start(Opts { config: Some(before), ..Default::default() }).await;
        assert_eq!(s.post("/api/auth/setup", json!({ "user": "alex", "password": "motdepasse1", "lang": lang })).await.status, 200);
        assert_eq!(s.state.config.read().unwrap()["lang"], lang);
        assert_eq!(s.state.config.read().unwrap()["releaseLang"], want);
        assert_eq!(s.state.watcher().list()["prefs"]["lang"], if lang == "fr" { "multivff" } else { "any" }, "suivi automatique");
    }
}
