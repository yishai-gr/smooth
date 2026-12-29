//! The night light of Windows, by way of the record it keeps in the registry. Windows notices a new one at once.
use crate::util::{now, reg_bytes, reg_set_bytes};
use smooth_core::night;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;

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
