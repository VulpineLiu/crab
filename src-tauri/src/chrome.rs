//! 窗口外观：让原生标题栏和窗口底色跟着应用主题走。
//!
//! 页面里的颜色由 CSS 管，但 Windows 的标题栏、边框和 resize 时露出的窗口底色
//! 都是系统画的，只要不显式告诉它，就会一直是「浅色系统默认」——墨夜主题下特别扎眼。
//!
//! 分层处理（全部尽力而为，失败静默，绝不阻塞启动）：
//! - 窗口底色：`WebviewWindow::set_background_color`，全平台支持，resize/首帧时露出的
//!   就是它（tauri.conf.json 里也配了纸张白的初始值）；
//! - 深浅色：`set_theme` 让 WebView2 的默认控件跟随；标题栏在 Win11 (22000+) 上还能
//!   用 DWMWA_CAPTION_COLOR 精确着色，Win10 只能整体深浅切换；
//! - Win10 的深色标题栏要走 Firefox 那套老配方：uxtheme 的 SetPreferredAppMode /
//!   AllowDarkModeForWindow（序号导出）+ DWM 的深色模式属性——20 号是 19041+ 才认的，
//!   更老的系统（如 18363）要用未公开的 19 号，两个都发一遍，失败就失败。

use tauri::utils::config::Color;

/// 一套主题在窗口层面的颜色
pub struct Chrome {
    /// 标题栏底色（仅 Win11+ 生效）
    caption: &'static str,
    /// 标题文字颜色（仅 Win11+ 生效）
    text: &'static str,
    /// 窗口描边（仅 Win11+ 生效）
    border: &'static str,
    /// WebView 底色：resize / 首帧前露出来的就是它
    background: &'static str,
    /// 是否需要深色窗口
    dark: bool,
}

/// 与 index.css 里的 --ll-pad / --ll-ink / --ll-desk-deep / --ll-desk 对齐
pub fn chrome_for(theme: &str) -> Chrome {
    match theme {
        "sepia" => Chrome {
            caption: "#efe0bd",
            text: "#4a3524",
            border: "#c9b088",
            background: "#d9c4a1",
            dark: false,
        },
        "ink" => Chrome {
            caption: "#1f2328",
            text: "#ece6d9",
            border: "#14171a",
            background: "#1b1e22",
            dark: true,
        },
        // 未知主题一律按纸张白处理，避免把窗口刷成透明或黑色
        _ => Chrome {
            caption: "#f8f2de",
            text: "#2a2420",
            border: "#93b4a7",
            background: "#a8c8bb",
            dark: false,
        },
    }
}

fn rgb(hex: &str) -> (u8, u8, u8) {
    let raw = hex.trim_start_matches('#');
    let pick = |i: usize| u8::from_str_radix(&raw[i..i + 2], 16).unwrap_or(0);
    (pick(0), pick(2), pick(4))
}

fn color(hex: &str) -> Color {
    let (r, g, b) = rgb(hex);
    Color(r, g, b, 255)
}

/// Windows 的 COLORREF 是 0x00BBGGRR，和 CSS 的 #RRGGBB 相反
#[cfg(target_os = "windows")]
fn colorref(hex: &str) -> u32 {
    let (r, g, b) = rgb(hex);
    (b as u32) << 16 | (g as u32) << 8 | r as u32
}

/// uxtheme.dll 里按序号导出的暗色开关（非公开 API，Chrome / Firefox / WindowsTerminal 都这么用）
#[cfg(target_os = "windows")]
mod uxtheme {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

    pub type SetPreferredAppMode = unsafe extern "system" fn(i32) -> i32;
    pub type AllowDarkModeForWindow = unsafe extern "system" fn(HWND, i32) -> i32;

    /// PreferredAppMode::AllowDark
    pub const ALLOW_DARK: i32 = 1;

    fn proc_by_ordinal(ordinal: u16) -> Option<*const ()> {
        let name: Vec<u16> = "uxtheme.dll\0".encode_utf16().collect();
        let module = unsafe { LoadLibraryW(name.as_ptr()) };
        if module.is_null() {
            return None;
        }
        let far = unsafe { GetProcAddress(module, ordinal as *const u8) };
        far.map(|f| f as *const ())
    }

    pub fn set_preferred_app_mode() -> Option<SetPreferredAppMode> {
        proc_by_ordinal(135).map(|p| unsafe { std::mem::transmute::<*const (), SetPreferredAppMode>(p) })
    }

    pub fn allow_dark_for_window() -> Option<AllowDarkModeForWindow> {
        proc_by_ordinal(133).map(|p| unsafe { std::mem::transmute::<*const (), AllowDarkModeForWindow>(p) })
    }
}

#[cfg(target_os = "windows")]
fn paint_titlebar(window: &tauri::WebviewWindow, chrome: &Chrome) {
    use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
    const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
    /// 19041 之前未公开的同一属性：老系统认这个，新系统直接报参数错
    const DWMWA_USE_IMMERSIVE_DARK_MODE_OLD: u32 = 19;
    const DWMWA_BORDER_COLOR: u32 = 34;
    const DWMWA_CAPTION_COLOR: u32 = 35;
    const DWMWA_TEXT_COLOR: u32 = 36;

    let Ok(hwnd) = window.hwnd() else { return };
    let hwnd = hwnd.0;

    if chrome.dark {
        if let Some(set_mode) = uxtheme::set_preferred_app_mode() {
            unsafe { set_mode(uxtheme::ALLOW_DARK) };
        }
        if let Some(allow) = uxtheme::allow_dark_for_window() {
            unsafe { allow(hwnd, 1) };
        }
    }

    let dark = u32::from(chrome.dark);
    unsafe {
        DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const u32 as *const _, 4);
        DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE_OLD, &dark as *const u32 as *const _, 4);
        DwmSetWindowAttribute(hwnd, DWMWA_CAPTION_COLOR, &colorref(chrome.caption) as *const u32 as *const _, 4);
        DwmSetWindowAttribute(hwnd, DWMWA_TEXT_COLOR, &colorref(chrome.text) as *const u32 as *const _, 4);
        DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, &colorref(chrome.border) as *const u32 as *const _, 4);
    }
}

/// 把某个主题刷到窗口上；启动时和切换主题时都走这里
pub fn apply(window: &tauri::WebviewWindow, theme: &str) -> Result<(), String> {
    let chrome = chrome_for(theme);
    window
        .set_background_color(Some(color(chrome.background)))
        .map_err(|e| e.to_string())?;
    let _ = window.set_theme(Some(if chrome.dark { tauri::Theme::Dark } else { tauri::Theme::Light }));
    #[cfg(target_os = "windows")]
    paint_titlebar(window, &chrome);
    Ok(())
}

/// 切换主题时调用：标题栏、边框、WebView 底色一起对齐
#[tauri::command]
pub fn set_window_chrome(window: tauri::WebviewWindow, theme: String) -> Result<(), String> {
    apply(&window, &theme)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 三个主题都得有完整的窗口色，且墨夜必须是深色
    #[test]
    fn every_theme_has_a_full_palette() {
        for (name, dark) in [("paper", false), ("sepia", false), ("ink", true)] {
            let c = chrome_for(name);
            assert_eq!(c.dark, dark, "{name} 的深浅色判断不对");
            for hex in [c.caption, c.text, c.border, c.background] {
                assert_eq!(hex.len(), 7, "{name} 的颜色 {hex} 不是 #RRGGBB");
                assert!(hex[1..].bytes().all(|b| b.is_ascii_hexdigit()));
            }
        }
    }

    /// 未知主题不能崩，也不能给出透明窗口
    #[test]
    fn unknown_theme_falls_back_to_paper() {
        let c = chrome_for("whatever");
        assert!(!c.dark);
        assert_eq!(c.background, "#a8c8bb");
    }

    #[test]
    fn hex_parsing_is_rrggbb() {
        assert_eq!(rgb("#f8f2de"), (0xf8, 0xf2, 0xde));
        assert_eq!(color("#1f2328"), Color(0x1f, 0x23, 0x28, 255));
    }

    /// COLORREF 是把 RGB 反过来放的，写反了标题栏会变色（红蓝互换）
    #[cfg(target_os = "windows")]
    #[test]
    fn colorref_swaps_red_and_blue() {
        assert_eq!(colorref("#df6b3c"), 0x003c_6bdf);
    }
}
