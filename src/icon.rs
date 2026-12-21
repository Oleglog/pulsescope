use std::ffi::c_void;
use std::ptr;
use windows_sys::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject};
use windows_sys::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, HICON, ICONINFO};

pub fn create_tray_icon() -> HICON {
    const W: usize = 16;
    const H: usize = 16;
    let mut pixels = [0u32; W * H];

    let bg = 0xFF141824u32;
    let cyan = 0xFF60CDFFu32;
    let purple = 0xFFA855F7u32;

    for px in &mut pixels {
        *px = bg;
    }

    // Simple 5-bar waveform icon
    let bars = [(2, 10, cyan), (5, 5, cyan), (8, 2, purple), (11, 6, purple), (14, 9, cyan)];
    for (x, top, color) in bars {
        for y in top..14 {
            pixels[y * W + x] = color;
            if x + 1 < W {
                pixels[y * W + x + 1] = color;
            }
        }
    }

    let mask = [0u8; (W * H) / 8];

    unsafe {
        let hbm_color = CreateBitmap(
            W as i32,
            H as i32,
            1,
            32,
            pixels.as_ptr() as *const c_void,
        );
        let hbm_mask = CreateBitmap(
            W as i32,
            H as i32,
            1,
            1,
            mask.as_ptr() as *const c_void,
        );
        if hbm_color.is_null() || hbm_mask.is_null() {
            if !hbm_color.is_null() {
                DeleteObject(hbm_color);
            }
            if !hbm_mask.is_null() {
                DeleteObject(hbm_mask);
            }
            return ptr::null_mut();
        }
        let info = ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: hbm_mask,
            hbmColor: hbm_color,
        };
        let icon = CreateIconIndirect(&info);
        DeleteObject(hbm_color);
        DeleteObject(hbm_mask);
        icon
    }
}
