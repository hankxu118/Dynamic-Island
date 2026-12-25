use super::*;

#[test]
fn native_taskbar_subregions_and_floating_handoff_hold_previous_pixels() {
    use crate::display_layout::{Bounds, Canvas};
    use crate::model::Dock;
    use eframe::egui_wgpu::capture::ReadbackRegion;
    let bounds = Bounds {
        left: -18000,
        top: -14000,
        right: -15440,
        bottom: -12400,
    };
    let canvas = Canvas {
        width: 1088.,
        height: 458.,
        half_extent: 320.,
        side: (600., 640.),
    };
    let origin = |hwnd| {
        let mut r = RECT::default();
        unsafe {
            GetWindowRect(hwnd, &mut r).unwrap();
        }
        (r.left, r.top)
    };
    unsafe {
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            windows::core::w!("BUTTON"),
            windows::core::w!(""),
            WS_POPUP | WS_VISIBLE,
            -18000,
            -14000,
            1088,
            458,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        let saved = hit().lock().unwrap_or_else(|e| e.into_inner()).clone();
        {
            let mut native = Window {
                taskbar_owned: Vec::new(),
                hwnd,
                capture_exclusion: Default::default(),
                crop: Crop::default(),
                layering: Layering::Pending,
                region: (0, 0, 0, 0),
                expanded: false,
                hook: HWINEVENTHOOK::default(),
                glass: None,
                backdrop: None,
                blur: false,
                blur_unavailable: false,
                opaque_surface: true,
                outline: ShapeAlpha::default(),
            };
            let lane = Some((-17456, 458.));
            assert!(native.place_on_display(1., bounds, 0., Dock::Bottom, (0, 0), canvas, lane));
            let fixed = origin(hwnd);
            let mut pixels = vec![0u8; 1088 * 458 * 4];
            let at = (430 * 1088 + 250) * 4;
            pixels[at..at + 4].copy_from_slice(&[67, 30, 20, 255]);
            assert!(native.present_frame([1088, 458], &pixels));
            let Layering::Active(layered) = &native.layering else {
                panic!("no layered surface")
            };
            let display = layered.display();
            let mut preserved = origin(display);
            for (step, (x, y, w, h)) in [
                (0, 384, 512, 74),
                (0, 256, 640, 202),
                (128, 128, 768, 330),
                (0, 0, 1024, 458),
                (128, 128, 640, 330),
                (0, 384, 512, 74),
            ]
            .into_iter()
            .enumerate()
            {
                let region = ReadbackRegion {
                    surface: [1088, 458],
                    origin: [x, y],
                    size: [w, h],
                };
                let mut data = vec![0u8; (w * h * 4) as usize];
                let pos = (((430 - y) * w + 250 - x) * 4) as usize;
                data[pos..pos + 4].copy_from_slice(&[67, 30, 20, 255]);
                assert!(native.place_on_display(
                    1.,
                    bounds,
                    0.,
                    Dock::Bottom,
                    (0, 0),
                    canvas,
                    lane
                ));
                assert_eq!(origin(hwnd), fixed);
                assert_eq!(origin(display), preserved);
                assert_eq!(
                    native.present_readback([w as usize, h as usize], &data, Some(region)),
                    Some(true)
                );
                preserved = origin(display);
                assert_eq!(
                    (preserved.0 + 250 - x as i32, preserved.1 + 430 - y as i32),
                    (fixed.0 + 250, fixed.1 + 430),
                    "resident pixel shifted in frame {step}"
                );
            }
            let center = (-16710, -13230);
            assert!(native.place_anchored(
                1.,
                bounds,
                0.,
                Dock::Top,
                (0, 0),
                canvas,
                None,
                Some(center),
                true
            ));
            let Layering::Active(layered) = &mut native.layering else {
                unreachable!()
            };
            layered.sync(hwnd, false);
            assert_eq!(
                origin(display),
                preserved,
                "old taskbar frame followed the new floating origin"
            );
            assert!(native.present_frame([1088, 458], &pixels));
            assert_eq!(origin(display), (center.0 - 544, center.1 - 229));
            for n in 1..=50 {
                let next = (center.0 + n * 5, center.1 - n);
                assert!(native.place_anchored(
                    1.,
                    bounds,
                    0.,
                    Dock::Top,
                    (0, 0),
                    canvas,
                    None,
                    Some(next),
                    false
                ));
                let Layering::Active(layered) = &mut native.layering else {
                    unreachable!()
                };
                layered.sync(hwnd, false);
                assert_eq!(origin(display), (next.0 - 544, next.1 - 229));
            }
        }
        *hit().lock().unwrap_or_else(|e| e.into_inner()) = saved;
        let _ = DestroyWindow(hwnd);
    }
}
