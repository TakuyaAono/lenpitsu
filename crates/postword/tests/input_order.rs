//! Even when keys are typed on while the screen is frozen, each one is drawn before the next is handled (the
//! fix in vendor/winit).
//!
//! Japanese input rewrites the text when a key arrives, while egui receives keys when it draws. If two or
//! more pile up in the same frame, a line break typed first is overtaken by the kana typed after it.
#![cfg(windows)]

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::platform::windows::EventLoopBuilderExtWindows;
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{Window, WindowId};

const VK_RETURN: usize = 0x0D;
const VK_LEFT: usize = 0x25;
/// The mark of a key that repeats because it is held down.
const REPEAT: isize = 1 << 30;

#[derive(Default)]
struct Probe {
    window: Option<Window>,
    sent: bool,
    seen: String,
}

impl Probe {
    /// Delivers at once what was typed while the screen was frozen.
    fn send(&self) {
        let RawWindowHandle::Win32(h) = self.window.as_ref().unwrap().window_handle().unwrap().as_raw() else { panic!("窓") };
        let post = |msg, key: usize, flags: isize| {
            let scan: isize = if key == VK_LEFT { 0x4B | 0x100 } else { 0x1C };
            let l = if key == 0 { 0 } else { 1 | (scan << 16) | flags };
            unsafe { PostMessageW(Some(HWND(h.hwnd.get() as *mut _)), msg, WPARAM(key), LPARAM(l)) }.unwrap();
        };
        for _ in 0..2 {
            post(WM_KEYDOWN, VK_RETURN, 0);
            post(WM_KEYUP, VK_RETURN, REPEAT | (1 << 31));
        }
        // Press, then type
        post(WM_LBUTTONDOWN, 0, 0);
        post(WM_LBUTTONUP, 0, 0);
        // A key that is held down goes on without waiting for the drawing
        post(WM_KEYDOWN, VK_LEFT, 0);
        post(WM_KEYDOWN, VK_LEFT, REPEAT);
        post(WM_KEYDOWN, VK_LEFT, REPEAT);
        post(WM_KEYDOWN, VK_RETURN, 0);
    }
}

impl ApplicationHandler for Probe {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        // Placed off the screen and not in front, so as not to disturb the person using the PC
        let attrs = Window::default_attributes().with_active(false).with_position(winit::dpi::PhysicalPosition::new(-30000, -30000));
        self.window = Some(el.create_window(attrs).unwrap());
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::RedrawRequested if !self.sent => {
                self.sent = true;
                self.send();
            }
            WindowEvent::RedrawRequested => self.seen.push('|'),
            WindowEvent::KeyboardInput { event, .. } if self.sent && event.state == ElementState::Pressed => {
                self.seen.push(if matches!(event.logical_key, winit::keyboard::Key::Named(winit::keyboard::NamedKey::Enter)) { 'E' } else { 'L' });
                if self.seen.matches('E').count() == 3 {
                    el.exit();
                }
            }
            WindowEvent::MouseInput { .. } => self.seen.push('m'),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, _: &ActiveEventLoop) {
        if !self.sent {
            self.window.as_ref().unwrap().request_redraw();
        }
    }
}

#[test]
fn each_key_is_drawn_before_the_next() {
    let el = EventLoop::builder().with_any_thread(true).build().unwrap();
    let mut p = Probe::default();
    el.run_app(&mut p).unwrap();
    // Between press and release, drawing is optional
    assert_eq!(p.seen.replace("m|m", "mm"), "E|E|mm|LLL|E");
}
