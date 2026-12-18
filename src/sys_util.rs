use std::path::{Path, PathBuf};
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, HWND};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_SZ,
};
use windows_sys::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};

const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VALUE: &str = "LivelyRS";

fn wide_str(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn is_autostart_enabled() -> bool {
    unsafe {
        let subkey = wide_str(RUN_SUBKEY);
        let val_name = wide_str(RUN_VALUE);
        let mut hkey: HKEY = null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) != ERROR_SUCCESS
        {
            return false;
        }
        let mut data_len: u32 = 0;
        let res = RegQueryValueExW(
            hkey,
            val_name.as_ptr(),
            null_mut(),
            null_mut(),
            null_mut(),
            &mut data_len,
        );
        RegCloseKey(hkey);
        res == ERROR_SUCCESS && data_len > 0
    }
}

pub fn set_autostart(enabled: bool) -> Result<(), String> {
    unsafe {
        let subkey = wide_str(RUN_SUBKEY);
        let val_name = wide_str(RUN_VALUE);
        let mut hkey: HKEY = null_mut();
        let open_res =
            RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_WRITE, &mut hkey);
        if open_res != ERROR_SUCCESS {
            return Err(format!("RegOpenKeyExW failed: {open_res}"));
        }

        let result = if enabled {
            let exe = std::env::current_exe()
                .map_err(|e| format!("current_exe failed: {e}"))?;
            let quoted = format!("\"{}\"", exe.to_string_lossy());
            let wide = wide_str(&quoted);
            let byte_len = (wide.len() * std::mem::size_of::<u16>()) as u32;
            let set_res = RegSetValueExW(
                hkey,
                val_name.as_ptr(),
                0,
                REG_SZ,
                wide.as_ptr() as *const u8,
                byte_len,
            );
            if set_res == ERROR_SUCCESS {
                Ok(())
            } else {
                Err(format!("RegSetValueExW failed: {set_res}"))
            }
        } else {
            let del_res = RegDeleteValueW(hkey, val_name.as_ptr());
            if del_res == ERROR_SUCCESS || del_res == ERROR_FILE_NOT_FOUND {
                Ok(())
            } else {
                Err(format!("RegDeleteValueW failed: {del_res}"))
            }
        };

        RegCloseKey(hkey);
        result
    }
}

pub fn pick_wallpaper_file(owner: HWND, initial_dir: &Path) -> Option<PathBuf> {
    unsafe {
        let filter: Vec<u16> = "Wallpaper Files (*.mp4;*.webm;*.mkv;*.mov;*.wmv;*.png;*.jpg;*.jpeg;*.webp)\0*.mp4;*.webm;*.mkv;*.mov;*.wmv;*.png;*.jpg;*.jpeg;*.webp\0All Files (*.*)\0*.*\0\0"
            .encode_utf16()
            .collect();
        let init_dir = wide_str(&initial_dir.to_string_lossy());
        let title = wide_str("Choose Wallpaper (Video or Image)");
        let mut file_buf = [0u16; 4096];

        let mut ofn: OPENFILENAMEW = std::mem::zeroed();
        ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        ofn.hwndOwner = owner;
        ofn.lpstrFilter = filter.as_ptr();
        ofn.lpstrFile = file_buf.as_mut_ptr();
        ofn.nMaxFile = file_buf.len() as u32;
        ofn.lpstrInitialDir = init_dir.as_ptr();
        ofn.lpstrTitle = title.as_ptr();
        ofn.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;

        if GetOpenFileNameW(&mut ofn) != 0 {
            let len = file_buf.iter().position(|&c| c == 0).unwrap_or(file_buf.len());
            let selected = String::from_utf16_lossy(&file_buf[..len]);
            if !selected.is_empty() {
                return Some(PathBuf::from(selected));
            }
        }
        None
    }
}

pub fn is_video_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| {
            matches!(
                e.to_ascii_lowercase().as_str(),
                "mp4" | "webm" | "mkv" | "mov" | "wmv" | "avi" | "m4v"
            )
        })
        .unwrap_or(false)
}
