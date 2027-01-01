//! Prise du clavier et de la souris par la carte.

/// Met au premier plan notre fenêtre `title`. Seules les fenêtres de ce programme sont parcourues.
///
/// `ViewportCommand::Focus` ferait la même chose, mais winit y simule un appui sur Alt : à éviter
/// à côté d'un jeu protégé par un anti-triche. À appeler sur le fil de l'interface.
#[cfg(windows)]
pub fn activate(title: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::SetForegroundWindow;
    let window = find(title);
    if !window.is_null() {
        // SAFETY: fenêtre de ce fil, trouvée à l'instant.
        unsafe { SetForegroundWindow(window) };
    }
}

/// Faux si notre fenêtre n'est sur aucun écran, par exemple après en avoir débranché un.
#[cfg(windows)]
pub fn on_screen(title: &str) -> bool {
    use windows_sys::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromWindow};
    let window = find(title);
    // SAFETY: fenêtre de ce fil, trouvée à l'instant.
    window.is_null() || !unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONULL) }.is_null()
}

#[cfg(not(windows))]
pub fn on_screen(_: &str) -> bool {
    true
}

/// Retire l'animation de Windows quand notre fenêtre `title` apparaît ou disparaît.
#[cfg(windows)]
pub fn no_animation(title: &str) {
    use windows_sys::Win32::Graphics::Dwm::{
        DWMWA_TRANSITIONS_FORCEDISABLED, DwmSetWindowAttribute,
    };
    let window = find(title);
    let on: i32 = 1;
    if !window.is_null() {
        // SAFETY: fenêtre de ce fil ; `on` vit pendant l'appel, et sa taille est la sienne.
        unsafe {
            DwmSetWindowAttribute(
                window,
                DWMWA_TRANSITIONS_FORCEDISABLED as u32,
                (&raw const on).cast(),
                size_of::<i32>() as u32,
            )
        };
    }
}

#[cfg(not(windows))]
pub fn no_animation(_: &str) {}

/// Retire le liseré et les coins ronds que Windows 11 ajoute à toute fenêtre.
#[cfg(windows)]
pub fn no_frame(title: &str) {
    use windows_sys::Win32::Graphics::Dwm::{
        DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DwmSetWindowAttribute,
    };
    /// `DWMWA_COLOR_NONE` et `DWMWCP_DONOTROUND`.
    const NO_COLOR: u32 = 0xFFFF_FFFE;
    const SQUARE: u32 = 1;
    let window = find(title);
    if window.is_null() {
        return;
    }
    for (what, value) in [
        (DWMWA_BORDER_COLOR, NO_COLOR),
        (DWMWA_WINDOW_CORNER_PREFERENCE, SQUARE),
    ] {
        // SAFETY: fenêtre de ce fil ; `value` vit pendant l'appel, et sa taille est la sienne.
        // Refusé par Windows 10, qui n'a rien à retirer.
        unsafe {
            DwmSetWindowAttribute(
                window,
                what as u32,
                (&raw const value).cast(),
                size_of::<u32>() as u32,
            )
        };
    }
}

#[cfg(not(windows))]
pub fn no_frame(_: &str) {}

/// De combien la souris est décalée du coin de notre fenêtre `title`, en pixels.
#[cfg(windows)]
pub fn grab(title: &str) -> Option<[i32; 2]> {
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetWindowRect};
    let (mut mouse, mut rect) = (POINT::default(), RECT::default());
    // SAFETY: les deux structures vivent pendant les appels ; une fenêtre nulle fait échouer.
    let ok = unsafe {
        GetCursorPos(&raw mut mouse) != 0 && GetWindowRect(find(title), &raw mut rect) != 0
    };
    ok.then_some([mouse.x - rect.left, mouse.y - rect.top])
}

#[cfg(not(windows))]
pub fn grab(_: &str) -> Option<[i32; 2]> {
    None
}

/// Amène notre fenêtre `title` sous la souris, tenue au point rendu par `grab`.
#[cfg(windows)]
pub fn drag_to_mouse(title: &str, [x, y]: [i32; 2]) {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetCursorPos, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos,
    };
    let window = find(title);
    let mut mouse = POINT::default();
    // SAFETY: `mouse` vit pendant l'appel ; la fenêtre, de ce fil, vient d'être trouvée.
    unsafe {
        if !window.is_null() && GetCursorPos(&raw mut mouse) != 0 {
            let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
            let (left, top) = (mouse.x - x, mouse.y - y);
            SetWindowPos(window, std::ptr::null_mut(), left, top, 0, 0, flags);
        }
    }
}

#[cfg(not(windows))]
pub fn drag_to_mouse(_: &str, _: [i32; 2]) {}

/// Fenêtre `title` de ce fil, ou un pointeur nul.
#[cfg(windows)]
fn find(title: &str) -> windows_sys::Win32::Foundation::HWND {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::WindowsAndMessaging::{EnumThreadWindows, GetWindowTextW};

    struct Search {
        title: Vec<u16>,
        found: HWND,
    }

    unsafe extern "system" fn visit(window: HWND, search: LPARAM) -> i32 {
        // SAFETY: `search` pointe sur le `Search` de l'appelant, vivant pendant l'énumération.
        let search = unsafe { &mut *(search as *mut Search) };
        let mut buffer = [0u16; 128];
        // SAFETY: la longueur passée est celle du tampon.
        let length = unsafe { GetWindowTextW(window, buffer.as_mut_ptr(), buffer.len() as i32) };
        if buffer[..length.max(0) as usize] == search.title[..] {
            search.found = window;
            return 0;
        }
        1
    }

    let mut search = Search {
        title: title.encode_utf16().collect(),
        found: std::ptr::null_mut(),
    };
    // SAFETY: `search` vit jusqu'à la fin de l'appel, qui est synchrone.
    unsafe {
        EnumThreadWindows(GetCurrentThreadId(), Some(visit), &raw mut search as LPARAM);
    }
    search.found
}

#[cfg(not(windows))]
pub fn activate(_: &str) {}

/// Texte du registre de Windows, s'il existe et n'est pas vide.
#[cfg(windows)]
fn registry(
    root: windows_sys::Win32::System::Registry::HKEY,
    key: &str,
    value: &str,
) -> Option<String> {
    use windows_sys::Win32::System::Registry::{RRF_RT_REG_SZ, RegGetValueW};
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (key, value) = (wide(key), wide(value));
    let mut buffer = [0u16; 1024];
    let mut size = size_of_val(&buffer) as u32;
    // SAFETY: les chaînes finissent par zéro et `size` est la taille du tampon.
    let status = unsafe {
        RegGetValueW(
            root,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &raw mut size,
        )
    };
    let end = buffer.iter().position(|c| *c == 0).unwrap_or(0);
    (status == 0 && end > 0).then(|| String::from_utf16_lossy(&buffer[..end]))
}

/// Dossiers où le jeu peut être installé, d'après la liste des programmes de Windows.
#[cfg(windows)]
pub fn game_dirs() -> Vec<std::path::PathBuf> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

    let mut dirs = Vec::new();
    for root in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        for software in ["SOFTWARE", "SOFTWARE\\WOW6432Node"] {
            // Lanceur de Battlestate, puis Steam.
            for game in ["EscapeFromTarkov", "Steam App 3932890"] {
                let key =
                    format!("{software}\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\{game}");
                dirs.extend(registry(root, &key, "InstallLocation").map(Into::into));
            }
        }
    }
    dirs
}

#[cfg(not(windows))]
pub fn game_dirs() -> Vec<std::path::PathBuf> {
    Vec::new()
}

/// Dossier de l'utilisateur, même déplacé vers OneDrive.
#[cfg(windows)]
fn known_folder(id: &windows_sys::core::GUID) -> Option<std::path::PathBuf> {
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::SHGetKnownFolderPath;

    let mut text: *mut u16 = std::ptr::null_mut();
    // SAFETY: `text` reçoit une chaîne terminée par zéro, à rendre avec `CoTaskMemFree` même en
    // cas d'échec.
    let path = unsafe {
        let status = SHGetKnownFolderPath(id, 0, std::ptr::null_mut(), &raw mut text);
        let path = (status == 0 && !text.is_null()).then(|| {
            let length = (0..).take_while(|i| *text.add(*i) != 0).count();
            String::from_utf16_lossy(std::slice::from_raw_parts(text, length))
        });
        CoTaskMemFree(text.cast());
        path
    }?;
    Some(path.into())
}

/// Dossier des captures du jeu, dans « Documents ».
#[cfg(windows)]
pub fn screenshots_dir() -> Option<std::path::PathBuf> {
    let documents = known_folder(&windows_sys::Win32::UI::Shell::FOLDERID_Documents)?;
    Some(documents.join("Escape From Tarkov").join("Screenshots"))
}

#[cfg(windows)]
pub fn desktop_dir() -> Option<std::path::PathBuf> {
    known_folder(&windows_sys::Win32::UI::Shell::FOLDERID_Desktop)
}

#[cfg(not(windows))]
pub fn desktop_dir() -> Option<std::path::PathBuf> {
    None
}

/// Montre ce fichier dans l'explorateur.
#[cfg(windows)]
pub fn reveal(path: &std::path::Path) {
    use std::os::windows::process::CommandExt;
    // Les guillemets n'entourent que le chemin : l'explorateur n'accepte pas la forme habituelle.
    let select = format!("/select,\"{}\"", path.display());
    let _ = std::process::Command::new("explorer")
        .raw_arg(select)
        .spawn();
}

#[cfg(not(windows))]
pub fn reveal(_: &std::path::Path) {}

/// Version de Windows.
#[cfg(windows)]
pub fn system() -> String {
    use windows_sys::Win32::System::Registry::HKEY_LOCAL_MACHINE;
    let key = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion";
    // « Windows 10 » même sous Windows 11 : c'est le numéro, 22000 ou plus, qui le dit.
    ["ProductName", "DisplayVersion", "CurrentBuild"]
        .iter()
        .filter_map(|value| registry(HKEY_LOCAL_MACHINE, key, value))
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(not(windows))]
pub fn system() -> String {
    std::env::consts::OS.to_owned()
}

#[cfg(not(windows))]
pub fn screenshots_dir() -> Option<std::path::PathBuf> {
    None
}

/// Met un fichier à la corbeille ; vrai s'il n'est plus là.
#[cfg(windows)]
pub fn recycle(path: &std::path::Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::{
        FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, SHFILEOPSTRUCTW,
        SHFileOperationW,
    };

    // Une liste de chemins : elle finit par deux zéros.
    let from: Vec<u16> = path.as_os_str().encode_wide().chain([0, 0]).collect();
    // SAFETY: une structure de nombres et de pointeurs, dont zéro est une valeur valable.
    let mut operation: SHFILEOPSTRUCTW = unsafe { std::mem::zeroed() };
    operation.wFunc = FO_DELETE;
    operation.pFrom = from.as_ptr();
    operation.fFlags = (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT) as u16;
    // SAFETY: `from` vit jusqu'à la fin de l'appel, qui est synchrone.
    unsafe { SHFileOperationW(&raw mut operation) };
    !path.exists()
}

#[cfg(not(windows))]
pub fn recycle(_: &std::path::Path) -> bool {
    false
}

/// Titre de la fenêtre active.
#[cfg(windows)]
fn front_title() -> String {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowTextW};
    let mut buffer = [0u16; 64];
    // SAFETY: la longueur passée est celle du tampon ; une fenêtre nulle donne un titre vide.
    let length = unsafe {
        GetWindowTextW(
            GetForegroundWindow(),
            buffer.as_mut_ptr(),
            buffer.len() as i32,
        )
    };
    String::from_utf16_lossy(&buffer[..length.max(0) as usize])
}

/// La fenêtre active porte-t-elle ce titre ?
#[cfg(windows)]
pub fn in_front(title: &str) -> bool {
    front_title() == title
}

#[cfg(not(windows))]
pub fn in_front(_: &str) -> bool {
    false
}

/// Le jeu est-il la fenêtre active ? Seul le titre de cette fenêtre est lu.
#[cfg(windows)]
pub fn game_in_front() -> bool {
    front_title()
        .replace(' ', "")
        .eq_ignore_ascii_case("EscapeFromTarkov")
}

#[cfg(not(windows))]
pub fn game_in_front() -> bool {
    false
}

/// Heure locale, comptée comme si elle était universelle, ramenée à la vraie heure universelle.
#[cfg(windows)]
pub fn local_to_utc(time: u64) -> u64 {
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::System::Time::{
        FileTimeToSystemTime, SystemTimeToFileTime, TzSpecificLocalTimeToSystemTime,
    };
    /// De 1601 à 1970, en millisecondes.
    const EPOCH: u64 = 11_644_473_600_000;
    if time == 0 {
        return 0;
    }
    let ticks = (time + EPOCH) * 10_000;
    let local = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let (mut from, mut to) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    let mut utc = FILETIME::default();
    // SAFETY: les structures vivent pendant les appels ; sans fuseau, Windows prend le sien.
    let ok = unsafe {
        FileTimeToSystemTime(&raw const local, &raw mut from) != 0
            && TzSpecificLocalTimeToSystemTime(std::ptr::null(), &raw const from, &raw mut to) != 0
            && SystemTimeToFileTime(&raw const to, &raw mut utc) != 0
    };
    let ticks = u64::from(utc.dwHighDateTime) << 32 | u64::from(utc.dwLowDateTime);
    if ok {
        (ticks / 10_000).saturating_sub(EPOCH)
    } else {
        time
    }
}

#[cfg(not(windows))]
pub fn local_to_utc(time: u64) -> u64 {
    time
}

/// Le jeu a-t-il une fenêtre, même réduite ? Seuls les titres des fenêtres sont comparés.
#[cfg(windows)]
pub fn game_open() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::FindWindowW;
    ["EscapeFromTarkov", "Escape From Tarkov"]
        .iter()
        .any(|title| {
            let title: Vec<u16> = title.encode_utf16().chain([0]).collect();
            // SAFETY: `title` finit par zéro et vit pendant l'appel.
            !unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) }.is_null()
        })
}

#[cfg(not(windows))]
pub fn game_open() -> bool {
    false
}

/// Le programme est-il lancé depuis un dossier réseau ?
#[cfg(windows)]
pub fn on_network(exe: &std::path::Path) -> bool {
    use std::path::{Component, Prefix};
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
    /// `DRIVE_REMOTE`, rangé ailleurs dans l'API.
    const REMOTE: u32 = 4;
    let Some(Component::Prefix(prefix)) = exe.components().next() else {
        return false;
    };
    match prefix.kind() {
        Prefix::UNC(..) | Prefix::VerbatimUNC(..) => true,
        Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => {
            let root = [u16::from(letter), u16::from(b':'), u16::from(b'\\'), 0];
            // SAFETY: `root` finit par zéro et vit pendant l'appel.
            unsafe { GetDriveTypeW(root.as_ptr()) == REMOTE }
        }
        _ => false,
    }
}

#[cfg(not(windows))]
pub fn on_network(_: &std::path::Path) -> bool {
    false
}

/// Zone utile de la fenêtre active, à l'écran : gauche, haut, largeur, hauteur, en pixels. À
/// appeler après `game_in_front`.
#[cfg(windows)]
pub fn front_area() -> Option<[i32; 4]> {
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetClientRect, GetForegroundWindow};
    let mut client = RECT::default();
    let mut origin = POINT::default();
    // SAFETY: les deux structures vivent pendant les appels ; une fenêtre disparue fait échouer
    // l'appel.
    let ok = unsafe {
        let window = GetForegroundWindow();
        GetClientRect(window, &raw mut client) != 0 && ClientToScreen(window, &raw mut origin) != 0
    };
    (ok && client.right > 0 && client.bottom > 0).then_some([
        origin.x,
        origin.y,
        client.right,
        client.bottom,
    ])
}

#[cfg(not(windows))]
pub fn front_area() -> Option<[i32; 4]> {
    None
}

/// Quart en haut à droite de la fenêtre active, où le jeu liste les extractions.
pub fn capture_corner() -> Option<tmo_vision::Image> {
    let [left, top, width, height] = front_area()?;
    capture([left + width - width / 2, top, width / 2, height / 2])
}

/// Une partie de l'écran. La carte y est effacée : elle porte les mêmes noms que le jeu.
#[cfg(windows)]
pub fn capture([left, top, width, height]: [i32; 4]) -> Option<tmo_vision::Image> {
    use windows_sys::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC,
        DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC, SRCCOPY, SelectObject,
    };

    if width <= 0 || height <= 0 {
        return None;
    }
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            // Négatif : première ligne en haut.
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut pixels = vec![0u8; width as usize * height as usize * 4];
    // SAFETY: chaque objet créé est rendu avant la fin du bloc, et `pixels` a la taille annoncée
    // par `info`. Un objet nul fait seulement échouer les appels suivants.
    let ok = unsafe {
        let screen = GetDC(std::ptr::null_mut());
        let memory = CreateCompatibleDC(screen);
        let bitmap = CreateCompatibleBitmap(screen, width, height);
        let previous = SelectObject(memory, bitmap);
        let copied = BitBlt(memory, 0, 0, width, height, screen, left, top, SRCCOPY) != 0;
        SelectObject(memory, previous);
        let lines = GetDIBits(
            memory,
            bitmap,
            0,
            height as u32,
            pixels.as_mut_ptr().cast(),
            &raw mut info,
            DIB_RGB_COLORS,
        );
        DeleteObject(bitmap);
        DeleteDC(memory);
        ReleaseDC(std::ptr::null_mut(), screen);
        copied && lines == height
    };
    if !ok {
        return None;
    }
    let ours = own_window();
    // Le plus souvent, elle n'est pas dans cette partie : inutile de tester chaque pixel.
    let ours = ours.filter(|r| {
        r.left < left + width && r.right > left && r.top < top + height && r.bottom > top
    });
    let inside = |x: i32, y: i32| {
        ours.is_some_and(|r| (r.left..r.right).contains(&x) && (r.top..r.bottom).contains(&y))
    };
    let rgb = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .enumerate()
        .flat_map(|(i, p)| {
            let (x, y) = (i as i32 % width, i as i32 / width);
            if inside(left + x, top + y) {
                [0; 3]
            } else {
                [p[2], p[1], p[0]]
            }
        });
    Some(tmo_vision::Image {
        width: width as usize,
        height: height as usize,
        rgb: rgb.collect(),
    })
}

/// Place de la carte à l'écran, si elle est visible. Utilisable depuis n'importe quel fil.
#[cfg(windows)]
fn own_window() -> Option<windows_sys::Win32::Foundation::RECT> {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowW, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
    };
    let title: Vec<u16> = crate::overlay::TITLE.encode_utf16().chain([0]).collect();
    let mut rect = RECT::default();
    let mut process = 0;
    // SAFETY: `title` finit par zéro, `rect` et `process` vivent pendant les appels.
    unsafe {
        let window = FindWindowW(std::ptr::null(), title.as_ptr());
        GetWindowThreadProcessId(window, &raw mut process);
        let shown = process == std::process::id()
            && IsWindowVisible(window) != 0
            && IsIconic(window) == 0
            && GetWindowRect(window, &raw mut rect) != 0;
        shown.then_some(rect)
    }
}

#[cfg(not(windows))]
pub fn capture(_: [i32; 4]) -> Option<tmo_vision::Image> {
    None
}
