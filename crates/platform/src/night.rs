//! The night light of Windows, by way of the record it keeps in the registry. Windows notices a new one at once.
use crate::util::{now, reg_bytes, reg_set_bytes};
use smooth_core::night;
use windows::core::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetClassNameW, GetWindowLongPtrW, GetWindowRect, IsWindowVisible, PostMessageW, SetLayeredWindowAttributes, SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE, LWA_ALPHA, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, WM_CLOSE, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT};
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};

const PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\CloudStore\Store\DefaultAccount\Current\default$windows.data.bluelightreduction.bluelightreductionstate\windows.data.bluelightreduction.bluelightreductionstate";

fn record() -> Option<Vec<u8>> {
    reg_bytes(HKEY_CURRENT_USER, PATH, "Data")
}
/// `None` when night light was never used, or is written down in a way we do not know.
pub fn get() -> Option<bool> {
    night::on(&record()?)
}
pub fn switch(on: bool) {
    let old = record();
    // A schedule may have been first.
    if old.as_deref().and_then(night::on) == Some(on) {
        return;
    }
    // With no record that is understood, a new one is made, so that the switch works at the first click.
    let new = old.as_deref().and_then(|d| night::switched(d, on, now() as u64)).or_else(|| night::fresh(on, now() as u64));
    if let Some(d) = new {
        let _ = reg_set_bytes(HKEY_CURRENT_USER, PATH, "Data", &d);
    }
}

/// Which button of the page says "turn on now" (`Some(true)`) or "turn off now" (`Some(false)`), by its words.
fn meaning(id: &str, name: &str) -> Option<bool> {
    // The name begins with invisible marks in Hebrew; the identifier of the button does not change with the language.
    if id.contains("ManualToggleOn") {
        return Some(true);
    }
    if id.contains("ManualToggleOff") {
        return Some(false);
    }
    let n = name.to_lowercase();
    if !(n.contains("now") || n.contains("עכשיו") || n.contains("כעת")) {
        return None;
    }
    if n.contains("turn on") || n.contains("הפעל") {
        Some(true)
    } else if n.contains("turn off") || n.contains("כבה") {
        Some(false)
    } else {
        None
    }
}
/// The frames of the apps of the store, and whether each is on the screen. The page of night light lives in one.
fn frames() -> Vec<(isize, bool, bool)> {
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        let mut name = [0u16; 32];
        let n = GetClassNameW(h, &mut name) as usize;
        if String::from_utf16_lossy(&name[..n]) == "ApplicationFrameWindow" {
            let mut r = RECT::default();\n            let _ = GetWindowRect(h, &mut r);\n            (*(l.0 as *mut Vec<(isize, bool, bool)>)).push((h.0 as isize, IsWindowVisible(h).as_bool(), r.left < -30000));
        }
        BOOL(1)
    }
    let mut all = vec![];
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut all as *mut _ as isize));
    }
    all
}
/// Newer versions of Windows keep the state of night light where the registry does not show it, and ignore what is
/// written there. What is left is the button of its own page: it is pressed there, and the page is closed again, all of it
/// while the window is see-through and out of the screen. Returns whether the button was found.
pub fn press(on: bool) -> bool {
    let tried = || -> Result<bool> {
        unsafe {
            let ui: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
            let button = ui.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_ButtonControlTypeId.0))?;
            // A window that was on the screen before is the user's, and is left alone.
            let before: Vec<isize> = frames().into_iter().filter(|f| f.1 && !f.2).map(|f| f.0).collect();
            crate::util::run("ms-settings:nightlight", "", false);
            let mut ours: Vec<isize> = vec![];
            let started = std::time::Instant::now();
            let mut looked = std::time::Instant::now();
            while started.elapsed() < std::time::Duration::from_secs(8) {
                std::thread::sleep(std::time::Duration::from_millis(2));
                for (h, visible, away) in frames() {
                    if visible && (away || !before.contains(&h)) && !ours.contains(&h) {
                        ours.push(h);
                    }
                }
                for h in &ours {
                    let h = HWND(*h as _);
                    // Fully see-through, out of the taskbar, not under the pointer, and out of the screen.
                    let style = GetWindowLongPtrW(h, GWL_EXSTYLE);
                    SetWindowLongPtrW(h, GWL_EXSTYLE, style | (WS_EX_LAYERED.0 | WS_EX_TOOLWINDOW.0 | WS_EX_TRANSPARENT.0) as isize);
                    let _ = SetLayeredWindowAttributes(h, Default::default(), 0, LWA_ALPHA);
                    let _ = SetWindowPos(h, None, -32000, -32000, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                }
                // Reading the page is slower than hiding it.
                if ours.is_empty() || looked.elapsed() < std::time::Duration::from_millis(80) {
                    continue;
                }
                looked = std::time::Instant::now();
                for h in &ours {
                    let Ok(frame) = ui.ElementFromHandle(HWND(*h as _)) else { continue };
                    let Ok(all) = frame.FindAll(TreeScope_Descendants, &button) else { continue };
                    for j in 0..all.Length()? {
                        let b = all.GetElement(j)?;
                        let id = b.CurrentAutomationId().map(|i| i.to_string()).unwrap_or_default();
                        let name = b.CurrentName().map(|n| n.to_string()).unwrap_or_default();
                        let Some(says) = meaning(&id, &name) else { continue };
                        // It says what pressing it does; already so, there is nothing to press.
                        if says == on {
                            b.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)?.Invoke()?;
                            std::thread::sleep(std::time::Duration::from_millis(400));
                        }
                        for h in &ours {
                            let _ = PostMessageW(Some(HWND(*h as _)), WM_CLOSE, WPARAM(0), LPARAM(0));
                        }
                        return Ok(true);
                    }
                }
            }
            for h in &ours {
                let _ = PostMessageW(Some(HWND(*h as _)), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            Ok(false)
        }
    };
    tried().unwrap_or(false)
}
