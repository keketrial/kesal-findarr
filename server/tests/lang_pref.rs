//! Réglage « Langue préférée des versions ». Un seul test : la préférence est globale au processus.
mod common;
use common::*;
use kesal_findarr::release::{best_of, pick};
use serde_json::json;

#[tokio::test]
async fn langue_preferee_des_versions() {
    let s = start(Opts::default()).await;
    let owner = s.owner().await;
    let vostfr_h265 = rel("Film.2024.VOSTFR.1080p.WEB.x265-G");
    let vf_h264 = rel("Film.2024.FRENCH.1080p.WEB.x264-G");
    let nu_h265 = rel("Film.2024.1080p.WEB.x265-G");
    let l = [vostfr_h265.clone(), vf_h264.clone(), nu_h265.clone()];

    // Par défaut : le français d'abord, puis sans mention, le VOSTFR seul en dernier.
    assert_eq!(s.get_as("/api/config", &owner).await.json["releaseLang"], "fr");
    assert_eq!(best_of(&l).unwrap().name, vf_h264.name);
    assert_eq!(pick(&l).unwrap().name, vf_h264.name);
    assert_eq!(best_of(&[vostfr_h265.clone(), nu_h265.clone()]).unwrap().name, nu_h265.name);
    assert_eq!(pick(&[vostfr_h265.clone()]).unwrap().name, vostfr_h265.name, "seul le VOSTFR existe : on le garde");

    // VOSTFR d'abord.
    assert_eq!(s.post_as("/api/config", json!({ "releaseLang": "vostfr" }), &owner).await.status, 200);
    assert_eq!(s.get_as("/api/config", &owner).await.json["releaseLang"], "vostfr");
    assert_eq!(best_of(&l).unwrap().name, vostfr_h265.name);
    assert_eq!(pick(&l).unwrap().name, vostfr_h265.name);
    assert_eq!(best_of(&[vf_h264.clone(), nu_h265.clone()]).unwrap().name, nu_h265.name);

    // Peu importe : le codec décide (H265 avant H264), la langue ne compte plus.
    assert_eq!(s.post_as("/api/config", json!({ "releaseLang": "any" }), &owner).await.status, 200);
    assert_eq!(s.get_as("/api/config", &owner).await.json["releaseLang"], "any");
    assert_ne!(best_of(&l).unwrap().name, vf_h264.name);
    assert_eq!(pick(&[vf_h264.clone(), vostfr_h265.clone()]).unwrap().name, vostfr_h265.name);

    // Valeur inconnue : retour au français d'abord.
    s.post_as("/api/config", json!({ "releaseLang": "n'importe quoi" }), &owner).await;
    assert_eq!(s.get_as("/api/config", &owner).await.json["releaseLang"], "fr");
    assert_eq!(best_of(&l).unwrap().name, vf_h264.name);
}
