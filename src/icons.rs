// Cross-monitor runtime icons without drawing a substitute title bar or
// touching Explorer's existing pinned shortcuts/application identity.
use crate::model::shell_icon_size;
use std::cell::{Cell, RefCell};
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
};

const CAPTION: usize = 2;
// Group 1 is reserved for the white-backed file/shortcut icon, not the
// live HWND. Both of the live shell paths use separate transparent artwork.
pub const TASKBAR: usize = 3;
#[derive(Clone, Copy, Default)]
struct WindowIcons {
    dpi: u32,
    large: Option<HICON>,
    small: Option<HICON>,
}
thread_local! {
    static WINDOW: Cell<WindowIcons> = const { Cell::new(WindowIcons { dpi: 0, large: None, small: None }) };
    static SHELL: RefCell<Vec<(i32,HICON)>> = const { RefCell::new(Vec::new()) };
}
unsafe fn load(owner: HWND, resource: usize, w: i32, h: i32) -> Option<HICON> {
    let instance = HINSTANCE(GetWindowLongPtrW(owner, GWLP_HINSTANCE) as _);
    if instance.is_invalid() {
        return None;
    }
    LoadImageW(
        instance,
        PCWSTR(resource as *const u16),
        IMAGE_ICON,
        w,
        h,
        LR_DEFAULTCOLOR,
    )
    .ok()
    .map(|handle| HICON(handle.0))
}
// Some shell surfaces ask for ICON_SMALL2 with a target DPI. Use the dedicated
// transparent app frames, not the smaller caption or white file icon.
pub unsafe fn shell_small(owner: HWND, requested_dpi: u32) -> Option<HICON> {
    let dpi = if requested_dpi == 0 {
        GetDpiForWindow(owner).max(96)
    } else {
        requested_dpi
    };
    let n = shell_icon_size(dpi);
    if let Some(cached) = SHELL.with(|icons| {
        icons
            .borrow()
            .iter()
            .find(|(s, _)| *s == n)
            .map(|(_, icon)| *icon)
    }) {
        return Some(cached);
    }
    let icon = load(owner, TASKBAR, n, n)?;
    SHELL.with(|icons| icons.borrow_mut().push((n, icon)));
    Some(icon)
}
pub unsafe fn refresh(owner: HWND) {
    let dpi = GetDpiForWindow(owner).max(96);
    let mut placed = WINDOW.get();
    if placed.dpi == dpi {
        return;
    }
    for (icon_type, resource, width, height, old) in [
        (ICON_BIG, TASKBAR, SM_CXICON, SM_CYICON, &mut placed.large),
        (
            ICON_SMALL,
            CAPTION,
            SM_CXSMICON,
            SM_CYSMICON,
            &mut placed.small,
        ),
    ] {
        let w = GetSystemMetricsForDpi(width, dpi).max(16);
        let h = GetSystemMetricsForDpi(height, dpi).max(16);
        if let Some(icon) = load(owner, resource, w, h) {
            let _ = SendMessageW(
                owner,
                WM_SETICON,
                WPARAM(icon_type as usize),
                LPARAM(icon.0 as _),
            );
            if let Some(last) = old.replace(icon) {
                let _ = DestroyIcon(last);
            }
        }
    }
    placed.dpi = dpi;
    WINDOW.set(placed);
}
pub unsafe fn release(owner: HWND) {
    let placed = WINDOW.take();
    for (kind, icon) in [(ICON_BIG, placed.large), (ICON_SMALL, placed.small)] {
        if let Some(icon) = icon {
            let _ = SendMessageW(owner, WM_SETICON, WPARAM(kind as usize), LPARAM(0));
            let _ = DestroyIcon(icon);
        }
    }
    for (_, icon) in SHELL.take() {
        let _ = DestroyIcon(icon);
    }
}
