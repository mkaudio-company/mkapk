//! Child windows that host a plugin editor, and Win32 mouse input.

use mkapk_host::{EditorHost, ParentWindowHandle, PluginEditor};

#[cfg(target_os = "windows")]
use mkapk_core::{Event, Modifiers, MouseButton, MouseEvent, PointerEvent, Pointf};

#[cfg(target_os = "windows")]
use std::ptr::null_mut;
#[cfg(target_os = "windows")]
use windows::Win32::Foundation::*;
#[cfg(target_os = "windows")]
use windows::Win32::Graphics::Gdi::*;
#[cfg(target_os = "windows")]
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
#[cfg(target_os = "windows")]
use windows::Win32::UI::HiDpi::*;
#[cfg(target_os = "windows")]
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
#[cfg(target_os = "windows")]
use windows::Win32::UI::WindowsAndMessaging::*;

#[cfg(target_os = "windows")]
struct EditorWindowState {
    editor: Box<dyn PluginEditor>,
    #[allow(dead_code)]
    host: Box<dyn EditorHost>,
    size: mkapk_core::Sizef,
}

/// How often `PluginEditor::idle` runs.
#[cfg(target_os = "windows")]
const IDLE_INTERVAL_MS: u32 = 16;

#[cfg(target_os = "windows")]
const IDLE_TIMER_ID: usize = 1;

/// Turns a left-button or mouse-move message into an [`Event`]. The mouse is
/// captured while the button is down, so that a drag can leave the window;
/// moves without the button held are ignored, as they are on macOS.
///
/// # Safety
/// The arguments must be those `hwnd`'s window procedure was called with.
#[cfg(target_os = "windows")]
pub unsafe fn translate_mouse_message(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> Option<Event> {
    const MK_LBUTTON: usize = 0x0001;
    const MK_SHIFT: usize = 0x0004;
    const MK_CONTROL: usize = 0x0008;

    // Signed: a captured drag can go left of or above the window.
    let position = Pointf::new(
        (lparam.0 & 0xFFFF) as u16 as i16 as f32,
        ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as f32,
    );
    let modifiers = Modifiers {
        shift: wparam.0 & MK_SHIFT != 0,
        ctrl: wparam.0 & MK_CONTROL != 0,
        ..Modifiers::default()
    };
    let button_event = MouseEvent {
        button: MouseButton::Left,
        position,
        modifiers,
        click_count: 1,
    };
    match msg {
        WM_LBUTTONDOWN => {
            SetCapture(hwnd);
            Some(Event::MouseDown(button_event))
        }
        WM_LBUTTONUP => {
            let _ = ReleaseCapture();
            Some(Event::MouseUp(button_event))
        }
        WM_MOUSEMOVE if wparam.0 & MK_LBUTTON != 0 => Some(Event::MouseMove(PointerEvent {
            position,
            modifiers,
        })),
        _ => None,
    }
}

#[cfg(target_os = "windows")]
pub struct Win32Window {
    hwnd: HWND,
}

#[cfg(not(target_os = "windows"))]
pub struct Win32Window {
    _private: (),
}

#[cfg(target_os = "windows")]
impl Win32Window {
    pub fn create(
        parent: ParentWindowHandle,
        width: u32,
        height: u32,
        mut editor: Box<dyn PluginEditor>,
        host: Box<dyn EditorHost>,
    ) -> Option<Self> {
        unsafe {
            let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }

        let parent_hwnd = match parent {
            ParentWindowHandle::Windows(ptr) => HWND(ptr),
            _ => return None,
        };

        let hinstance = unsafe { GetModuleHandleW(None).ok()? };
        let class_name = windows::core::w!("GuiPluginEditorClass");

        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: WNDCLASS_STYLES(0),
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: HINSTANCE(hinstance.0),
            hIcon: HICON(null_mut()),
            hCursor: HCURSOR(null_mut()),
            hbrBackground: HBRUSH(null_mut()),
            lpszMenuName: windows::core::PCWSTR(null_mut()),
            lpszClassName: class_name,
            hIconSm: HICON(null_mut()),
        };

        let atom = unsafe { RegisterClassExW(&wc) };
        if atom == 0 {
            let err = unsafe { GetLastError() };
            if err != ERROR_CLASS_ALREADY_EXISTS {
                return None;
            }
        }

        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                class_name,
                windows::core::w!(""),
                WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN,
                0,
                0,
                width as i32,
                height as i32,
                Some(parent_hwnd),
                Some(HMENU(null_mut())),
                Some(HINSTANCE(hinstance.0)),
                None,
            )
            .ok()?
        };

        if hwnd.0.is_null() {
            return None;
        }

        let size = mkapk_core::Sizef::new(width as f32, height as f32);
        editor.open(ParentWindowHandle::Windows(hwnd.0), &*host);
        editor.resize(size);
        let state = Box::new(EditorWindowState { editor, host, size });
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(state) as isize);
            SetTimer(Some(hwnd), IDLE_TIMER_ID, IDLE_INTERVAL_MS, None);
        }

        Some(Self { hwnd })
    }

    pub fn request_repaint(&self) {
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
            let _ = UpdateWindow(self.hwnd);
        }
    }

    pub fn client_size(&self) -> mkapk_core::Sizef {
        unsafe {
            let mut rect = RECT::default();
            if GetClientRect(self.hwnd, &mut rect).is_ok() {
                mkapk_core::Sizef::new(
                    (rect.right - rect.left) as f32,
                    (rect.bottom - rect.top) as f32,
                )
            } else {
                mkapk_core::Sizef::new(0.0, 0.0)
            }
        }
    }

    pub fn dpi(&self) -> u32 {
        unsafe {
            let dpi = GetDpiForWindow(self.hwnd);
            if dpi == 0 { 96 } else { dpi }
        }
    }
}

#[cfg(not(target_os = "windows"))]
impl Win32Window {
    pub fn create(
        _parent: ParentWindowHandle,
        _width: u32,
        _height: u32,
        _editor: Box<dyn PluginEditor>,
        _host: Box<dyn EditorHost>,
    ) -> Option<Self> {
        None
    }

    pub fn request_repaint(&self) {}

    pub fn client_size(&self) -> mkapk_core::Sizef {
        mkapk_core::Sizef::new(0.0, 0.0)
    }

    pub fn dpi(&self) -> u32 {
        96
    }
}

#[cfg(target_os = "windows")]
unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_SIZE => {
            let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut EditorWindowState;
            if !state.is_null() {
                let mut rect = RECT::default();
                if GetClientRect(hwnd, &mut rect).is_ok() {
                    let size = mkapk_core::Sizef::new(
                        (rect.right - rect.left) as f32,
                        (rect.bottom - rect.top) as f32,
                    );
                    (*state).size = size;
                    (*state).editor.resize(size);
                    let _ = InvalidateRect(Some(hwnd), None, false);
                    let _ = UpdateWindow(hwnd);
                }
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut EditorWindowState;
            if !state.is_null() {
                let _ = InvalidateRect(Some(hwnd), None, false);
                let _ = UpdateWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let _ = ValidateRect(Some(hwnd), None);
            LRESULT(0)
        }
        WM_DESTROY => {
            let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut EditorWindowState;
            if !state.is_null() {
                let _ = KillTimer(Some(hwnd), IDLE_TIMER_ID);
                let _ = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                let mut state = Box::from_raw(state);
                state.editor.close();
            }
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == IDLE_TIMER_ID => {
            let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut EditorWindowState;
            if !state.is_null() {
                (*state).editor.idle();
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MOUSEMOVE => {
            let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut EditorWindowState;
            if !state.is_null() {
                match translate_mouse_message(hwnd, msg, wparam, lparam) {
                    Some(Event::MouseDown(event)) => {
                        let _ = (*state).editor.on_mouse_down(&event);
                    }
                    Some(Event::MouseUp(event)) => {
                        let _ = (*state).editor.on_mouse_up(&event);
                    }
                    Some(Event::MouseMove(event)) => {
                        let _ = (*state).editor.on_mouse_move(&event);
                    }
                    _ => {}
                }
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn win32_window_exports() {
        let _ = std::mem::size_of::<Win32Window>();
    }
}
