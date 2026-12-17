//! Icons of installed software, read from the local disk.
//!
//! A catalog row for something that is not installed has no local file, and Arca never
//! downloads icons, so only installed software can show its own icon. Windows already knows
//! where each program's icon lives: the uninstall keys' `DisplayIcon` names a file and an index
//! inside it, and that file is read as data — nothing in it runs.
//!
//! The extraction is written against the Win32 API and takes the same route Arke does with
//! `IShellItemImageFactory`; `SHDefExtractIconW` is used instead because uninstall entries name a
//! file and an index, and it needs no COM apartment.

use std::collections::HashMap;
use std::path::PathBuf;
#[cfg(windows)]
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits,
    GetObjectW, HBITMAP, HDC, HGDIOBJ, ReleaseDC,
};
#[cfg(windows)]
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE,
    RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW,
};
#[cfg(windows)]
use windows::Win32::UI::Shell::SHDefExtractIconW;
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};
#[cfg(windows)]
use windows::core::PCWSTR;
#[cfg(windows)]
use windows::core::PWSTR;

/// Where an installed program's icon lives: a file and the index inside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct IconSource {
    pub path: PathBuf,
    pub index: i32,
}

/// Decoded icon pixels: straight alpha, row-major RGBA.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct IconPixels {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl IconPixels {
    /// Whether every pixel is fully transparent, which would draw nothing.
    pub(crate) fn is_blank(&self) -> bool {
        self.rgba
            .as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| pixel[3] == 0)
    }
}

/// The largest frame Windows keeps inside an icon file.
const LARGEST_ICON: u32 = 256;

/// The smallest frame worth asking for; below it Windows returns a blurry upscale.
const SMALLEST_ICON: u32 = 16;

/// `DisplayIcon` as the uninstall keys write it: an optional quoted path plus an optional
/// index, e.g. `"C:\Program Files\7-Zip\7zFM.exe",0` or `C:\Apps\a, b\tool.exe,-125`.
/// An empty or relative value is refused rather than guessed at.
pub(crate) fn parse_display_icon(value: &str) -> Option<IconSource> {
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    let (path, index) = if let Some(quoted) = value.strip_prefix('"') {
        let end = quoted.find('"')?;
        let rest = quoted.get(end + 1..)?.trim();
        let index = match rest.strip_prefix(',') {
            Some(index) => Some(index.trim()),
            None if rest.is_empty() => None,
            None => return None,
        };
        (quoted.get(..end)?.trim(), index)
    } else if let Some((path, index)) = value.rsplit_once(',') {
        if is_index(index.trim()) {
            (path.trim(), Some(index.trim()))
        } else {
            (value, None)
        }
    } else {
        (value, None)
    };
    let index = match index {
        Some(text) => text.parse::<i32>().ok()?,
        None => 0,
    };
    if path.is_empty() {
        return None;
    }
    let path = expand_environment(path);
    if !path.is_absolute() {
        return None;
    }
    Some(IconSource { path, index })
}

/// Whether the text after a comma is a resource index rather than part of a path.
fn is_index(text: &str) -> bool {
    !text.is_empty()
        && text
            .strip_prefix('-')
            .unwrap_or(text)
            .chars()
            .all(|c| c.is_ascii_digit())
}

/// Installed programs by lowercase display name, as the uninstall keys name them.
///
/// The inventory Arca shows comes from the package managers, which report the display names
/// Windows registers here, so an exact name match is the whole mapping: a row the registry does
/// not know keeps its initials instead of borrowing another program's icon.
#[cfg(windows)]
// SAFETY: every call below passes a NUL-terminated key path and an owned key handle, and each
// handle is closed on the same path it was opened on. Nothing here reads or writes memory the
// system does not own.
#[allow(unsafe_code)]
pub(crate) fn installed_icons() -> HashMap<String, IconSource> {
    let mut icons = HashMap::new();
    for (root, path) in uninstall_roots() {
        let mut uninstall = HKEY::default();
        // The uninstall key itself has to be opened first: enumerating the root would walk
        // HKLM's own top-level keys instead of the programs under it.
        let status = unsafe {
            RegOpenKeyExW(
                root,
                PCWSTR(wide(path).as_ptr()),
                None,
                KEY_READ,
                &mut uninstall,
            )
        };
        if status.0 != 0 {
            continue;
        }
        let mut name = vec![0u16; 512];
        for index in 0..4096u32 {
            let mut len = name.len() as u32;
            let status = unsafe {
                RegEnumKeyExW(
                    uninstall,
                    index,
                    Some(PWSTR(name.as_mut_ptr())),
                    &mut len,
                    None,
                    None,
                    None,
                    None,
                )
            };
            if status.0 != 0 {
                break;
            }
            let entry = String::from_utf16_lossy(&name[..len as usize]);
            let mut key = HKEY::default();
            let status = unsafe {
                RegOpenKeyExW(
                    uninstall,
                    PCWSTR(wide(&entry).as_ptr()),
                    None,
                    KEY_READ,
                    &mut key,
                )
            };
            if status.0 != 0 {
                continue;
            }
            let display = read_string(key, "DisplayName");
            let icon = read_string(key, "DisplayIcon");
            let _ = unsafe { RegCloseKey(key) };
            if let (Some(display), Some(icon)) = (display, icon)
                && let Some(source) = parse_display_icon(&icon)
            {
                icons.entry(display.trim().to_lowercase()).or_insert(source);
            }
        }
        let _ = unsafe { RegCloseKey(uninstall) };
    }
    icons
}

#[cfg(not(windows))]
pub(crate) fn installed_icons() -> HashMap<String, IconSource> {
    HashMap::new()
}

/// Reads the icon `source` names at about `px` pixels, or `None` when the file has no such
/// icon. The file is read as data; nothing in it runs.
#[cfg(windows)]
// SAFETY: the path is NUL-terminated, the returned icon handle is destroyed after its pixels are
// copied out, and no pointer outlives this function.
#[allow(unsafe_code)]
pub(crate) fn icon_pixels(source: &IconSource, px: u32) -> Option<IconPixels> {
    let side = px.clamp(SMALLEST_ICON, LARGEST_ICON);
    let path = wide(&source.path.to_string_lossy());
    let mut large = HICON::default();
    let status = unsafe {
        SHDefExtractIconW(
            PCWSTR(path.as_ptr()),
            source.index,
            0,
            Some(&mut large),
            None,
            side,
        )
    };
    if status.is_err() || large.is_invalid() {
        return None;
    }
    let pixels = unsafe { pixels_of(large) };
    let _ = unsafe { DestroyIcon(large) };
    pixels
}

#[cfg(not(windows))]
pub(crate) fn icon_pixels(_source: &IconSource, _px: u32) -> Option<IconPixels> {
    None
}

#[cfg(windows)]
fn uninstall_roots() -> [(HKEY, &'static str); 3] {
    [
        (
            HKEY_LOCAL_MACHINE,
            "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        ),
        (
            HKEY_LOCAL_MACHINE,
            "SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        ),
        (
            HKEY_CURRENT_USER,
            "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        ),
    ]
}

#[cfg(windows)]
// SAFETY: both calls pass a NUL-terminated value name; the second writes into a buffer sized by
// the length the first call reported, and `len` is never trusted beyond that size.
#[allow(unsafe_code)]
fn read_string(key: HKEY, name: &str) -> Option<String> {
    let name = wide(name);
    let mut len = 0u32;
    let mut kind = REG_VALUE_TYPE::default();
    let status = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR(name.as_ptr()),
            None,
            Some(&mut kind),
            None,
            Some(&mut len),
        )
    };
    if status.0 != 0 || len == 0 {
        return None;
    }
    let mut buffer = vec![0u8; len as usize];
    let status = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR(name.as_ptr()),
            None,
            Some(&mut kind),
            Some(buffer.as_mut_ptr()),
            Some(&mut len),
        )
    };
    if status.0 != 0 || (kind != REG_SZ && kind != REG_EXPAND_SZ) {
        return None;
    }
    buffer.truncate(len as usize);
    let units: Vec<u16> = buffer
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .collect();
    let text = String::from_utf16_lossy(&units);
    let text = text.trim_end_matches('\0').trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// Widens text for a `PCWSTR` argument, NUL-terminated as the API expects.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Expands `%ProgramFiles%`-style variables. An unknown name is left alone so the path simply
/// fails to open rather than pointing somewhere invented.
#[cfg(windows)]
// SAFETY: the source string is NUL-terminated and the destination slice is sized by the call
// that reports how much space the expansion needs.
#[allow(unsafe_code)]
fn expand_environment(path: &str) -> PathBuf {
    use windows::Win32::System::Environment::ExpandEnvironmentStringsW;

    let source = wide(path);
    let needed = unsafe { ExpandEnvironmentStringsW(PCWSTR(source.as_ptr()), None) };
    if needed == 0 {
        return PathBuf::from(path);
    }
    let mut buffer = vec![0u16; needed as usize];
    let written = unsafe { ExpandEnvironmentStringsW(PCWSTR(source.as_ptr()), Some(&mut buffer)) };
    if written == 0 || written > needed {
        return PathBuf::from(path);
    }
    PathBuf::from(String::from_utf16_lossy(&buffer[..written as usize - 1]))
}

#[cfg(not(windows))]
fn expand_environment(path: &str) -> PathBuf {
    PathBuf::from(path)
}

/// Keeps the pixels the icon's own bitmaps hold: the colour bitmap, with the mask standing in
/// for transparency when the colour bitmap has no alpha channel (icons older than 32-bit ones).
#[cfg(windows)]
// SAFETY: takes an icon handle the caller owns and returns copied pixels; the bitmaps it created
// are deleted before returning.
#[allow(unsafe_code)]
unsafe fn pixels_of(icon: HICON) -> Option<IconPixels> {
    let mut info = ICONINFO::default();
    unsafe { GetIconInfo(icon, &mut info) }.ok()?;
    let color = info.hbmColor;
    let mask = info.hbmMask;
    let mut pixels = if color.is_invalid() {
        None
    } else {
        unsafe { bitmap_pixels(color) }
    };
    if !color.is_invalid() {
        let _ = unsafe { DeleteObject(HGDIOBJ(color.0)) };
    }
    let mask_alpha = if mask.is_invalid() {
        None
    } else {
        let alpha = unsafe { mask_alpha(mask, pixels.as_ref()) };
        let _ = unsafe { DeleteObject(HGDIOBJ(mask.0)) };
        alpha
    };
    if let (Some(pixels), Some(alpha)) = (pixels.as_mut(), mask_alpha) {
        for (pixel, alpha) in pixels.rgba.as_chunks_mut::<4>().0.iter_mut().zip(alpha) {
            pixel[3] = alpha;
        }
    }
    pixels.filter(|pixels| !pixels.is_blank())
}

#[cfg(windows)]
// SAFETY: the buffer handed to `GetDIBits` is sized from the bitmap's own dimensions.
#[allow(unsafe_code)]
unsafe fn bitmap_pixels(bitmap: HBITMAP) -> Option<IconPixels> {
    let mut info = BITMAP::default();
    let read = unsafe {
        GetObjectW(
            HGDIOBJ(bitmap.0),
            std::mem::size_of::<BITMAP>() as i32,
            Some(&raw mut info as *mut core::ffi::c_void),
        )
    };
    if read == 0 || info.bmWidth <= 0 || info.bmHeight <= 0 {
        return None;
    }
    let width = info.bmWidth as u32;
    let height = info.bmHeight as u32;
    let mut header = BITMAPINFO::default();
    header.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    header.bmiHeader.biWidth = info.bmWidth;
    header.bmiHeader.biHeight = -info.bmHeight;
    header.bmiHeader.biPlanes = 1;
    header.bmiHeader.biBitCount = 32;
    header.bmiHeader.biCompression = BI_RGB.0;
    let mut rgba = vec![0u8; (width * height * 4) as usize];
    let dc: HDC = unsafe { GetDC(None) };
    let lines = unsafe {
        GetDIBits(
            dc,
            bitmap,
            0,
            height,
            Some(rgba.as_mut_ptr() as *mut core::ffi::c_void),
            &mut header,
            DIB_RGB_COLORS,
        )
    };
    let _ = unsafe { ReleaseDC(None, dc) };
    if lines == 0 {
        return None;
    }
    let mut any_alpha = false;
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
        any_alpha |= pixel[3] != 0;
    }
    if !any_alpha {
        for pixel in rgba.as_chunks_mut::<4>().0 {
            pixel[3] = 255;
        }
    }
    Some(IconPixels {
        width,
        height,
        rgba,
    })
}

/// Alpha per pixel from an icon's 1-bit mask: a set bit means "transparent", which is how
/// Windows kept icons transparent before alpha channels.
#[cfg(windows)]
// SAFETY: the buffer handed to `GetDIBits` is sized from the mask's own stride.
#[allow(unsafe_code)]
unsafe fn mask_alpha(mask: HBITMAP, pixels: Option<&IconPixels>) -> Option<Vec<u8>> {
    let pixels = pixels?;
    let width = pixels.width;
    let height = pixels.height;
    let mut header = BITMAPINFO::default();
    header.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    header.bmiHeader.biWidth = width as i32;
    header.bmiHeader.biHeight = -(height as i32);
    header.bmiHeader.biPlanes = 1;
    header.bmiHeader.biBitCount = 1;
    header.bmiHeader.biCompression = BI_RGB.0;
    // Mask rows are padded to a 32-bit boundary.
    let stride = (width.div_ceil(32) * 4) as usize;
    let mut bits = vec![0u8; stride * height as usize];
    let dc: HDC = unsafe { GetDC(None) };
    let lines = unsafe {
        GetDIBits(
            dc,
            mask,
            0,
            height,
            Some(bits.as_mut_ptr() as *mut core::ffi::c_void),
            &mut header,
            DIB_RGB_COLORS,
        )
    };
    let _ = unsafe { ReleaseDC(None, dc) };
    if lines == 0 {
        return None;
    }
    let mut alpha = vec![255u8; (width * height) as usize];
    for y in 0..height as usize {
        for x in 0..width as usize {
            let byte = bits[y * stride + x / 8];
            if byte & (0x80 >> (x % 8)) != 0 {
                alpha[y * width as usize + x] = 0;
            }
        }
    }
    Some(alpha)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quoted_path_keeps_its_spaces() {
        let source = parse_display_icon("\"C:\\Program Files\\7-Zip\\7zFM.exe\",0").unwrap();
        assert_eq!(source.index, 0);
        assert!(source.path.ends_with("7zFM.exe"));
        assert!(source.path.to_string_lossy().contains("Program Files"));
    }

    #[test]
    fn an_unquoted_value_may_still_carry_an_index() {
        let source = parse_display_icon("C:\\Apps\\comma, name\\tool.exe,-125").unwrap();
        assert_eq!(source.index, -125);
        assert!(source.path.to_string_lossy().contains("comma, name"));
    }

    #[test]
    fn a_comma_inside_a_path_is_not_an_index() {
        let source = parse_display_icon("C:\\Apps\\a, b\\tool.exe").unwrap();
        assert_eq!(source.index, 0);
        assert!(source.path.to_string_lossy().ends_with("a, b\\tool.exe"));
    }

    #[test]
    fn a_relative_or_empty_value_is_refused() {
        assert!(parse_display_icon("").is_none());
        assert!(parse_display_icon("   ").is_none());
        assert!(parse_display_icon("tool.exe").is_none());
        assert!(parse_display_icon("\"C:\\a\\b.exe").is_none());
    }

    #[cfg(windows)]
    #[test]
    fn a_real_program_yields_pixels() {
        let root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_owned());
        let source = IconSource {
            path: PathBuf::from(format!("{root}\\System32\\notepad.exe")),
            index: 0,
        };
        let pixels = icon_pixels(&source, 32).expect("notepad has an icon");
        assert_eq!(
            pixels.rgba.len(),
            (pixels.width * pixels.height * 4) as usize
        );
        assert!(pixels.width >= 16);
        assert!(!pixels.is_blank());
        let distinct: std::collections::HashSet<&[u8]> = pixels
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|pixel| &pixel[..3])
            .collect();
        assert!(distinct.len() > 8, "an icon is not one flat colour");
    }

    #[cfg(windows)]
    #[test]
    fn a_missing_file_has_no_icon() {
        let source = IconSource {
            path: PathBuf::from("C:\\Arca-does-not-exist\\tool.exe"),
            index: 0,
        };
        assert!(icon_pixels(&source, 32).is_none());
    }

    #[cfg(windows)]
    #[test]
    fn the_uninstall_keys_name_some_installed_program() {
        let icons = installed_icons();
        assert!(!icons.is_empty(), "this machine has installed software");
        assert!(icons.values().all(|source| source.path.is_absolute()));
    }
}
