//! The night light of Windows, by way of the record it keeps in the registry. Windows notices a new one at once.
use crate::util::{now, reg_bytes, reg_set_bytes};
use smooth_core::night;
use windows::core::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::{GetWindowLongPtrW, PostMessageW, SetLayeredWindowAttributes, SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE, LWA_ALPHA, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, WM_CLOSE, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};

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
/// Newer versions of Windows keep the state of night light where the registry does not show it, and ignore what is
/// written there. What is left is the button of its own page: it is pressed there, and the page is closed again.
/// Returns whether it was found.
pub fn press(on: bool) -> bool {
    let tried = || -> Result<bool> {
        unsafe {
            let ui: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
            let button = ui.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_ButtonControlTypeId.0))?;
            let frames_now = || -> Result<Vec<(IUIAutomationElement, isize)>> {
                let all = ui.GetRootElement()?.FindAll(TreeScope_Children, &ui.CreateTrueCondition()?)?;
                let mut out = vec![];
                for i in 0..all.Length()? {
                    let f = all.GetElement(i)?;
                    if f.CurrentClassName().map(|c| c.to_string()).unwrap_or_default() == "ApplicationFrameWindow" {
                        let h = f.CurrentNativeWindowHandle().map(|h| h.0 as isize).unwrap_or(0);
                        out.push((f, h));
                    }
                }
                Ok(out)
            };
            // A window that was there before is the user's, and is left alone.
            let before: Vec<isize> = frames_now()?.into_iter().map(|f| f.1).collect();
            crate::util::run("ms-settings:nightlight", "", false);
            for _ in 0..400 {
                std::thread::sleep(std::time::Duration::from_millis(15));
                for (frame, handle) in frames_now()? {
                    let new = !before.contains(&handle);
                    // Out of sight at once, so that nothing shows of the page.
                    if new {
                        // Fully see-through, out of the taskbar, and not under the pointer.
                        let h = HWND(handle as _);
                        let style = GetWindowLongPtrW(h, GWL_EXSTYLE);
                        SetWindowLongPtrW(h, GWL_EXSTYLE, style | (WS_EX_LAYERED.0 | WS_EX_TOOLWINDOW.0 | WS_EX_TRANSPARENT.0) as isize);
                        let _ = SetLayeredWindowAttributes(h, Default::default(), 0, LWA_ALPHA);
                        let _ = SetWindowPos(HWND(handle as _), None, -32000, -32000, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                    }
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
                        if new {
                            let _ = PostMessageW(Some(HWND(handle as _)), WM_CLOSE, WPARAM(0), LPARAM(0));
                        }
                        return Ok(true);
                    }
                }
            }
            Ok(false)
        }
    };
    tried().unwrap_or(false)
}
