//! Ce qui est propre à Windows : données dans le profil de l'utilisateur, une seule instance, icône près de l'horloge (Ouvrir / Quitter),
//! journal dans un fichier (l'appli n'a pas de fenêtre).
use crate::i18n::t;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::{Arc, OnceLock};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::Storage::FileSystem::GetLogicalDrives;
use windows_sys::Win32::System::Console::{SetStdHandle, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{ShellExecuteW, Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS: &str = "KesalFindarrTray";
const TRAY: u32 = WM_APP + 1;
const OPEN: usize = 1;
const QUIT: usize = 2;

struct App {
    url: Box<dyn Fn() -> String + Send + Sync>,
    stop: Arc<tokio::sync::Notify>,
    /// Message « la barre des tâches vient de (re)démarrer » : il faut y remettre l'icône.
    taskbar: u32,
}
static APP: OnceLock<App> = OnceLock::new();

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// Dossier des données par défaut, et réglages facultatifs de « findarr.env » (mêmes noms que les variables d'environnement).
pub fn prepare() {
    if std::env::var_os("DATA_DIR").is_none() {
        let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
        std::env::set_var("DATA_DIR", base.join("Findarr"));
    }
    let _ = dotenvy::from_path(data_dir().join("findarr.env"));
}

fn data_dir() -> PathBuf {
    PathBuf::from(std::env::var_os("DATA_DIR").unwrap_or_default())
}

/// Tout ce que l'appli écrit va dans « findarr.log » (repart de zéro au-delà de 2 Mo).
pub fn log_to_file() {
    use std::os::windows::io::IntoRawHandle;
    let _ = std::fs::create_dir_all(data_dir());
    let file = data_dir().join("findarr.log");
    if std::fs::metadata(&file).map_or(false, |m| m.len() > 2_000_000) {
        let _ = std::fs::remove_file(&file);
    }
    if let Ok(f) = std::fs::OpenOptions::new().create(true).append(true).open(&file) {
        let h = f.into_raw_handle(); // reste ouvert toute la vie de l'appli
        unsafe {
            SetStdHandle(STD_OUTPUT_HANDLE, h as _);
            SetStdHandle(STD_ERROR_HANDLE, h as _);
        }
    }
}

/// Les lecteurs (« C:\ », « D:\ »…).
pub fn drives() -> Vec<String> {
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8).filter(|i| mask & (1 << i) != 0).map(|i| format!("{}:\\", (b'A' + i) as char)).filter(|d| Path::new(d).is_dir()).collect()
}

pub fn error_box(text: &str) {
    unsafe { MessageBoxW(null_mut(), wide(text).as_ptr(), wide("Findarr").as_ptr(), MB_ICONERROR | MB_SETFOREGROUND) };
}

pub fn open_browser(url: &str) {
    unsafe { ShellExecuteW(null_mut(), wide("open").as_ptr(), wide(url).as_ptr(), null(), null(), SW_SHOWNORMAL) };
}

fn running() -> Option<HWND> {
    let h = unsafe { FindWindowW(wide(CLASS).as_ptr(), null()) };
    (!h.is_null()).then_some(h)
}

/// L'appli tourne déjà : on lui demande (sauf démarrage silencieux) d'ouvrir le navigateur.
pub fn already_running(open: bool) -> bool {
    let Some(h) = running() else { return false };
    if open {
        unsafe { PostMessageW(h, WM_COMMAND, OPEN, 0) };
    }
    true
}

/// « kesal-findarr.exe stop » (installation, désinstallation) : arrêt propre, 15 s au plus.
pub fn stop() {
    if let Some(h) = running() {
        unsafe { PostMessageW(h, WM_COMMAND, QUIT, 0) };
    }
    for _ in 0..150 {
        if running().is_none() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    std::thread::sleep(std::time::Duration::from_millis(300)); // le temps que le programme rende son fichier
}

/// Icône près de l'horloge. `stop` est prévenu quand on choisit « Quitter » ou quand Windows s'arrête.
pub fn tray(url: impl Fn() -> String + Send + Sync + 'static, stop: Arc<tokio::sync::Notify>) {
    let taskbar = unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) };
    if APP.set(App { url: Box::new(url), stop, taskbar }).is_err() {
        return;
    }
    std::thread::spawn(|| unsafe {
        let instance = GetModuleHandleW(null());
        let class = wide(CLASS);
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(proc);
        wc.hInstance = instance;
        wc.lpszClassName = class.as_ptr();
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(0, class.as_ptr(), wide("Findarr").as_ptr(), 0, 0, 0, 0, 0, null_mut(), null_mut(), instance, null());
        if hwnd.is_null() {
            eprintln!("icône : {}", std::io::Error::last_os_error());
            return;
        }
        Shell_NotifyIconW(NIM_ADD, &icon(hwnd));
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    });
}

/// À appeler juste avant de quitter, sinon l'icône reste affichée jusqu'au passage de la souris.
pub fn remove_icon() {
    if let Some(h) = running() {
        unsafe { Shell_NotifyIconW(NIM_DELETE, &icon(h)) };
    }
}

unsafe fn icon(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut n: NOTIFYICONDATAW = std::mem::zeroed();
    n.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    n.hWnd = hwnd;
    n.uID = 1;
    n.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    n.uCallbackMessage = TRAY;
    n.hIcon = LoadIconW(GetModuleHandleW(null()), 1 as _);
    if n.hIcon.is_null() {
        n.hIcon = LoadIconW(null_mut(), IDI_APPLICATION);
    }
    for (d, c) in n.szTip.iter_mut().zip("Findarr".encode_utf16()) {
        *d = c;
    }
    n
}

fn quit() {
    if let Some(a) = APP.get() {
        a.stop.notify_one();
    }
}

fn open() {
    if let Some(a) = APP.get() {
        open_browser(&(a.url)());
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        TRAY => match l as u32 {
            WM_LBUTTONUP => open(),
            WM_RBUTTONUP | WM_CONTEXTMENU => {
                let menu = CreatePopupMenu();
                AppendMenuW(menu, MF_STRING, OPEN, wide(&t("Ouvrir Findarr")).as_ptr());
                AppendMenuW(menu, MF_SEPARATOR, 0, null());
                AppendMenuW(menu, MF_STRING, QUIT, wide(&t("Quitter Findarr")).as_ptr());
                let mut p = POINT { x: 0, y: 0 };
                GetCursorPos(&mut p);
                SetForegroundWindow(hwnd); // sinon le menu ne se ferme pas en cliquant ailleurs
                TrackPopupMenu(menu, TPM_RIGHTBUTTON, p.x, p.y, 0, hwnd, null());
                DestroyMenu(menu);
            }
            _ => {}
        },
        WM_COMMAND => match w & 0xffff {
            OPEN => open(),
            QUIT => quit(),
            _ => {}
        },
        WM_CLOSE => quit(),
        WM_QUERYENDSESSION => return 1,
        WM_ENDSESSION => {
            if w != 0 {
                quit();
                std::thread::sleep(std::time::Duration::from_secs(4)); // Windows ferme l'appli dès le retour
            }
        }
        m if APP.get().is_some_and(|a| a.taskbar == m) => {
            Shell_NotifyIconW(NIM_ADD, &icon(hwnd));
        }
        _ => return DefWindowProcW(hwnd, msg, w, l),
    }
    0
}
