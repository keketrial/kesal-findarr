//! Flux des derniers ajouts : des entrées à vieille date au milieu des récentes n'arrêtent pas la lecture.
mod common;
use common::*;

/// 250 ajouts, un par minute, du plus récent au plus ancien. Le 5e et le 50e portent une date vieille de trois ans.
async fn site(asked: std::sync::Arc<std::sync::atomic::AtomicUsize>) -> Fake {
    fake_fn(move |req| {
        let asked = asked.clone();
        async move {
            asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let from: usize = query_of(&req).get("offset").and_then(|o| o.parse().ok()).unwrap_or(0);
            let now = chrono::Utc::now();
            let items: String = (from..(from + 100).min(250))
                .map(|n| {
                    let old = n == 5 || n == 50;
                    let date = now - if old { chrono::Duration::days(1000) } else { chrono::Duration::minutes(n as i64) };
                    format!(r#"<item><title>T{n}</title><pubDate>{}</pubDate><enclosure url="http://x/{n}" length="1"/><torznab:attr name="category" value="5000"/><torznab:attr name="tmdbid" value="{n}"/></item>"#, date.to_rfc2822())
                })
                .collect();
            axum::response::IntoResponse::into_response(format!(r#"<?xml version="1.0"?><rss xmlns:torznab="http://torznab.com/schemas/2015/feed"><channel>{items}</channel></rss>"#))
        }
    })
    .await
}

#[tokio::test]
async fn une_vieille_date_n_arrete_pas_la_lecture_du_flux() {
    let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let site = site(asked.clone()).await;
    let t = kesal_findarr::torznab::Torznab::new();
    let ago = |min: i64| (chrono::Utc::now() - chrono::Duration::minutes(min)).timestamp_millis();

    // Après trois heures d'arrêt : deux pages lues, rien d'oublié sauf les deux entrées mal datées.
    let feed = t.latest(&site.base, "k", ago(180)).await.unwrap();
    assert!(feed.complete);
    assert!(feed.items.iter().any(|i| i.tmdbid == "170"), "l'ajout d'il y a 170 minutes est vu");
    assert!((177..=180).contains(&feed.items.len()), "{}", feed.items.len());
    assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 2);

    // En temps normal, une seule demande suffit.
    let feed = t.latest(&site.base, "k", ago(15)).await.unwrap();
    assert!(feed.complete && (13..=15).contains(&feed.items.len()));
    assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 3);
}
