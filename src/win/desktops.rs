//! Windows virtual desktops (Win+Tab / Ctrl+Win+Left/Right).
//!
//! Which desktop a window is on comes from the documented `IVirtualDesktopManager`; the list of
//! desktops and their names come from Explorer's registry key.

use super::native::{reg_get_binary, reg_get_string, tap_switch_desktop};
use crate::session::Desktop;
use crate::wheel::DesktopId;
use std::ffi::c_void;
use windows_sys::core::{GUID, HRESULT};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};

const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\VirtualDesktops";

const CLSID_VIRTUAL_DESKTOP_MANAGER: GUID = GUID::from_u128(0xaa509086_5ca9_4c25_8f95_589d3c07b48a);
const IID_IVIRTUAL_DESKTOP_MANAGER: GUID = GUID::from_u128(0xa5cd92ff_29be_454c_8d04_d82879fb3f1b);

#[repr(C)]
struct ManagerVtbl {
    query_interface: usize,
    add_ref: usize,
    release: usize,
    is_window_on_current_virtual_desktop: usize,
    get_window_desktop_id: unsafe extern "system" fn(this: *mut c_void, hwnd: HWND, id: *mut GUID) -> HRESULT,
    move_window_to_desktop: usize,
}

pub struct VirtualDesktops {
    manager: *mut c_void,
}

/// GUID in its in-memory byte layout (the same layout the registry stores), as a u128.
fn guid_key(bytes: &[u8]) -> DesktopId {
    let mut b = [0u8; 16];
    b.copy_from_slice(&bytes[..16]);
    u128::from_le_bytes(b)
}

fn guid_to_key(g: &GUID) -> DesktopId {
    let mut b = [0u8; 16];
    b[0..4].copy_from_slice(&g.data1.to_le_bytes());
    b[4..6].copy_from_slice(&g.data2.to_le_bytes());
    b[6..8].copy_from_slice(&g.data3.to_le_bytes());
    b[8..16].copy_from_slice(&g.data4);
    u128::from_le_bytes(b)
}

/// "{xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx}" from the in-memory layout.
fn guid_string(b: &[u8]) -> String {
    let d1 = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    let d2 = u16::from_le_bytes([b[4], b[5]]);
    let d3 = u16::from_le_bytes([b[6], b[7]]);
    format!(
        "{{{d1:08x}-{d2:04x}-{d3:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}}}",
        b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]
    )
}

impl VirtualDesktops {
    /// Needs COM initialised on this thread.
    pub fn new() -> VirtualDesktops {
        let mut manager: *mut c_void = std::ptr::null_mut();
        let hr = unsafe {
            CoCreateInstance(&CLSID_VIRTUAL_DESKTOP_MANAGER, std::ptr::null_mut(), CLSCTX_ALL, &IID_IVIRTUAL_DESKTOP_MANAGER, &mut manager)
        };
        if hr < 0 {
            manager = std::ptr::null_mut();
        }
        VirtualDesktops { manager }
    }

    /// Desktops in the order Task View shows them. Empty if Windows has never had more than one.
    pub fn desktops(&self) -> Vec<Desktop> {
        let Some(ids) = reg_get_binary(KEY, "VirtualDesktopIDs") else { return Vec::new() };
        ids.chunks_exact(16)
            .enumerate()
            .map(|(i, b)| {
                let name = reg_get_string(&format!(r"{KEY}\Desktops\{}", guid_string(b)), "Name")
                    .map(|n| n.trim().to_string())
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| format!("Desk {}", i + 1));
                Desktop { id: guid_key(b), name }
            })
            .collect()
    }

    /// The desktop you're looking at right now (0 if unknown).
    pub fn current(&self) -> DesktopId {
        // Windows 11 keeps it here...
        if let Some(b) = reg_get_binary(KEY, "CurrentVirtualDesktop").filter(|b| b.len() == 16) {
            return guid_key(&b);
        }
        // ...Windows 10 keeps it per logon session.
        let mut session = 0u32;
        unsafe {
            windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId(std::process::id(), &mut session);
        }
        let key = format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\SessionInfo\{session}\VirtualDesktops");
        reg_get_binary(&key, "CurrentVirtualDesktop").filter(|b| b.len() == 16).map(|b| guid_key(&b)).unwrap_or(0)
    }

    pub fn window_desktop(&self, hwnd: HWND) -> DesktopId {
        if self.manager.is_null() {
            return 0;
        }
        unsafe {
            let vtbl = *(self.manager as *const *const ManagerVtbl);
            let mut id: GUID = std::mem::zeroed();
            if ((*vtbl).get_window_desktop_id)(self.manager, hwnd, &mut id) == 0 {
                return guid_to_key(&id);
            }
        }
        0
    }

    /// Move to another desktop the same way you would by hand. Returns how many steps it took.
    pub fn switch(from: usize, to: usize) -> usize {
        let steps = to as i64 - from as i64;
        for _ in 0..steps.abs() {
            tap_switch_desktop(steps > 0);
        }
        steps.unsigned_abs() as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guid_layouts_agree() {
        let g = GUID::from_u128(0xaa509086_5ca9_4c25_8f95_589d3c07b48a);
        let mut b = [0u8; 16];
        b[0..4].copy_from_slice(&g.data1.to_le_bytes());
        b[4..6].copy_from_slice(&g.data2.to_le_bytes());
        b[6..8].copy_from_slice(&g.data3.to_le_bytes());
        b[8..16].copy_from_slice(&g.data4);
        assert_eq!(guid_key(&b), guid_to_key(&g));
        assert_eq!(guid_string(&b), "{aa509086-5ca9-4c25-8f95-589d3c07b48a}");
    }
}
