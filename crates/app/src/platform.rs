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

/// Dossiers où le jeu peut être installé, d'après la liste des programmes de Windows.
#[cfg(windows)]
pub fn game_dirs() -> Vec<std::path::PathBuf> {
    use windows_sys::Win32::System::Registry::{
        HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW,
    };

    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let value = wide("InstallLocation");
    let mut dirs = Vec::new();
    for root in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        for software in ["SOFTWARE", "SOFTWARE\\WOW6432Node"] {
            // Lanceur de Battlestate, puis Steam.
            for game in ["EscapeFromTarkov", "Steam App 3932890"] {
                let key = wide(&format!(
                    "{software}\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\{game}"
                ));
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
                if status == 0 && end > 0 {
                    dirs.push(String::from_utf16_lossy(&buffer[..end]).into());
                }
            }
        }
    }
    dirs
}

#[cfg(not(windows))]
pub fn game_dirs() -> Vec<std::path::PathBuf> {
    Vec::new()
}

/// Dossier des captures du jeu, dans « Documents », même déplacé vers OneDrive.
#[cfg(windows)]
pub fn screenshots_dir() -> Option<std::path::PathBuf> {
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{FOLDERID_Documents, SHGetKnownFolderPath};

    let mut text: *mut u16 = std::ptr::null_mut();
    // SAFETY: `text` reçoit une chaîne terminée par zéro, à rendre avec `CoTaskMemFree` même en
    // cas d'échec.
    let documents = unsafe {
        let status =
            SHGetKnownFolderPath(&FOLDERID_Documents, 0, std::ptr::null_mut(), &raw mut text);
        let path = (status == 0 && !text.is_null()).then(|| {
            let length = (0..).take_while(|i| *text.add(*i) != 0).count();
            String::from_utf16_lossy(std::slice::from_raw_parts(text, length))
        });
        CoTaskMemFree(text.cast());
        path
    }?;
    let documents = std::path::PathBuf::from(documents);
    Some(documents.join("Escape From Tarkov").join("Screenshots"))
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

/// Le jeu est-il la fenêtre active ? Seul le titre de cette fenêtre est lu.
#[cfg(windows)]
pub fn game_in_front() -> bool {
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
    let title = String::from_utf16_lossy(&buffer[..length.max(0) as usize]);
    title
        .replace(' ', "")
        .eq_ignore_ascii_case("EscapeFromTarkov")
}

#[cfg(not(windows))]
pub fn game_in_front() -> bool {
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
