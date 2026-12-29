// Windows : icône et description du programme. Rien à faire ailleurs.
fn main() {
    println!("cargo:rerun-if-changed=assets/findarr.ico");
    if std::env::var("CARGO_CFG_WINDOWS").is_ok() {
        let mut r = winresource::WindowsResource::new();
        r.set_icon_with_id("assets/findarr.ico", "1");
        r.set("ProductName", "Findarr");
        r.set("FileDescription", "Findarr");
        r.set("LegalCopyright", "GPL-3.0-or-later");
        if let Err(e) = r.compile() {
            println!("cargo:warning=icône non intégrée : {e}");
        }
    }
}
