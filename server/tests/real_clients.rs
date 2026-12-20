//! Essais contre de VRAIS clients (Transmission, Deluge) : ignorés par défaut, car ils demandent des conteneurs.
//!   TR_URL=http://localhost:19091 TR_USER=tuser TR_PASS=tpass DE_URL=http://localhost:18112 DE_PASS=deluge \
//!   cargo test --test real_clients -- --ignored --nocapture
use kesal_findarr::downloader::{Conf, Downloader, Kind};
use kesal_findarr::qbit::Added;

/// Un .torrent minimal mais valide (1 fichier de 5 octets), unique par `nom`.
fn torrent(nom: &str) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(format!("d8:announce31:http://tracker.invalid/announce4:infod6:lengthi5e4:name{}:{}12:piece lengthi16384e6:pieces20:", nom.len(), nom).as_bytes());
    b.extend_from_slice(&[7u8; 20]);
    b.extend_from_slice(b"ee");
    b
}

fn conf(kind: Kind, url: &str, user: &str, pass: &str) -> Conf {
    Conf { kind, url: url.into(), user: user.into(), pass: pass.into(), savepath: String::new(), category: "arr".into(), folder: String::new() }
}

#[tokio::test]
#[ignore]
async fn transmission_reel() {
    let (url, user, pass) = (std::env::var("TR_URL").unwrap(), std::env::var("TR_USER").unwrap_or_default(), std::env::var("TR_PASS").unwrap_or_default());
    let d = Downloader::new();
    let c = conf(Kind::Transmission, &url, &user, &pass);
    println!("ping : {}", d.ping(&c).await.unwrap());
    let nom = format!("film-test-{}", std::process::id());
    assert_eq!(d.add(&c, &torrent(&nom), "release-1.torrent").await.unwrap(), Some(Added::Added));
    assert_eq!(d.add(&c, &torrent(&nom), "release-1.torrent").await.unwrap(), Some(Added::Duplicate), "le même torrent est un doublon");
    let l = d.active(&c, false).await.unwrap();
    println!("en cours : {l:?}");
    assert!(l.iter().any(|x| x["name"] == nom.as_str()), "le torrent ajouté est listé");
    let mauvais = conf(Kind::Transmission, &url, "x", "y");
    println!("mauvais identifiants : {:?}", d.ping(&mauvais).await.err().map(|e| e.msg));
    assert!(Downloader::new().ping(&mauvais).await.is_err());
    let off = conf(Kind::Transmission, "http://127.0.0.1:9", "", "");
    println!("injoignable : {:?}", d.ping(&off).await.err().map(|e| e.msg));
}

#[tokio::test]
#[ignore]
async fn deluge_reel() {
    let (url, pass) = (std::env::var("DE_URL").unwrap(), std::env::var("DE_PASS").unwrap_or_else(|_| "deluge".into()));
    let d = Downloader::new();
    let c = conf(Kind::Deluge, &url, "", &pass);
    println!("ping : {}", d.ping(&c).await.unwrap());
    let nom = format!("film-test-{}", std::process::id());
    assert_eq!(d.add(&c, &torrent(&nom), "release-1.torrent").await.unwrap(), Some(Added::Added));
    assert_eq!(d.add(&c, &torrent(&nom), "release-1.torrent").await.unwrap(), Some(Added::Duplicate), "le même torrent est un doublon");
    let l = d.active(&c, false).await.unwrap();
    println!("en cours : {l:?}");
    assert!(l.iter().any(|x| x["name"] == nom.as_str()), "le torrent ajouté est listé");
    let mauvais = conf(Kind::Deluge, &url, "", "pas-le-bon");
    println!("mauvais mot de passe : {:?}", Downloader::new().ping(&mauvais).await.err().map(|e| e.msg));
    assert!(Downloader::new().ping(&mauvais).await.is_err());
}
