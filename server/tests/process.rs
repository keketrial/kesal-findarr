//! Le vrai programme : arrêt demandé par Docker, et refus de démarrer sur un fichier des comptes abîmé.
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

fn launch(dir: &Path, port: u16) -> Child {
    Command::new(env!("CARGO_BIN_EXE_kesal-findarr"))
        .env_clear()
        .envs([("PORT", port.to_string()), ("DATA_DIR", dir.display().to_string()), ("RANGEMENT", "off".into())])
        .current_dir(dir)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}
fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}
fn wait(c: &mut Child, max: Duration) -> Option<std::process::ExitStatus> {
    let t = Instant::now();
    while t.elapsed() < max {
        if let Some(s) = c.try_wait().unwrap() {
            return Some(s);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = c.kill();
    None
}

#[test]
fn docker_stop_arrete_proprement_meme_avec_une_connexion_ouverte() {
    let (d, port) = (tempfile::tempdir().unwrap(), free_port());
    let mut c = launch(d.path(), port);
    let t = Instant::now();
    let open = loop {
        match std::net::TcpStream::connect(("127.0.0.1", port)) {
            Ok(s) => break s,
            Err(_) if t.elapsed() < Duration::from_secs(10) => std::thread::sleep(Duration::from_millis(50)),
            Err(e) => panic!("le programme ne répond pas : {e}"),
        }
    };
    Command::new("kill").args(["-TERM", &c.id().to_string()]).status().unwrap();
    let status = wait(&mut c, Duration::from_secs(9)).expect("doit s'arrêter avant les 10 s de Docker");
    assert_eq!(status.code(), Some(0), "arrêt voulu, pas coupure");
    drop(open);
}

#[test]
fn un_fichier_des_comptes_abime_empeche_le_demarrage_et_rien_n_est_efface() {
    for damaged in ["", "{\"secret\": \"abc", "{\"guests\": 12}"] {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("auth.json"), damaged).unwrap();
        let list = r#"{"af78302a953b":[{"type":"movie","tmdbId":"5","title":"Dune","year":"2021","poster":"","at":"2026-12-25T11:06:00.760Z","copied":false}]}"#;
        std::fs::write(d.path().join("mylist.json"), list).unwrap();
        let mut c = launch(d.path(), free_port());
        let status = wait(&mut c, Duration::from_secs(10)).expect("doit refuser de démarrer");
        assert_eq!(status.code(), Some(1), "{damaged:?}");
        let mut why = String::new();
        std::io::Read::read_to_string(&mut c.stderr.take().unwrap(), &mut why).unwrap();
        assert!(why.contains("auth.json"), "le message nomme le fichier : {why}");
        assert_eq!(std::fs::read_to_string(d.path().join("auth.json")).unwrap(), damaged, "le fichier reste tel quel");
        assert_eq!(std::fs::read_to_string(d.path().join("mylist.json")).unwrap(), list, "la liste des invités est intacte");
    }
}
