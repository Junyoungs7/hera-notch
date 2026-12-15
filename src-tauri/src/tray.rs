// 트레이 아이콘 + 알림(노치로).
// - 트레이 왼쪽 클릭 = 노치 열기 · 오른쪽 클릭 = 메뉴 (lib.rs start_ui).
// - 알림은 노치 알림으로 (W3). 맥이 연결되면 트레이 아이콘에 초록 점.
use std::sync::atomic::{AtomicBool, Ordering};

use tauri::image::Image;
use tauri::AppHandle;

static CONNECTED: AtomicBool = AtomicBool::new(false);

/// 트레이 아이콘에 초록 점 (오른쪽 아래, 테두리는 투명하게 파서 어떤 작업 표시줄 색에도 보이게)
pub fn dot_rgba(rgba: &[u8], w: u32, h: u32) -> Vec<u8> {
    let mut px = rgba.to_vec();
    let (cx, cy, r) = (w as f64 * 0.76, h as f64 * 0.76, w as f64 * 0.2);
    let ring = r + w as f64 * 0.07;
    for y in 0..h {
        for x in 0..w {
            let d = ((x as f64 + 0.5 - cx).powi(2) + (y as f64 + 0.5 - cy).powi(2)).sqrt();
            let i = ((y * w + x) * 4) as usize;
            if d <= r {
                px[i..i + 4].copy_from_slice(&[0x6c, 0xcb, 0x5f, 0xff]);
            } else if d <= ring {
                px[i + 3] = 0;
            }
        }
    }
    px
}

/// 엔진 상태가 바뀔 때 (link.rs) — 연결됨이 바뀐 때만 아이콘을 바꾼다 (알림은 link::refresh 가 기기마다).
/// 트레이 set_* 는 화면 스레드를 기다린다 → 기다리지 않게 통째로 넘긴다. 부른 쪽이 refresh 잠금을 쥐고 있어,
/// 화면 스레드가 그 잠금을 기다리면 서로 멈췄다(1.0.0 — 서브 PC 절전 뒤 헤라가 얼어붙음)
pub fn set_connected(app: &AppHandle, on: bool) {
    if CONNECTED.swap(on, Ordering::Relaxed) == on {
        return;
    }
    let _ = app.run_on_main_thread(move || {
        let a = crate::app(); // 복제 없이 (다른 스레드에서 복제하면 tao Rc 가 어긋난다)
        let (Some(t), Some(base)) = (a.tray_by_id("main"), a.default_window_icon()) else { return };
        let icon = if on { Image::new_owned(dot_rgba(base.rgba(), base.width(), base.height()), base.width(), base.height()) } else { base.clone().to_owned() };
        let _ = t.set_icon(Some(icon));
        let _ = t.set_tooltip(Some(if on { "Hera · 기기 연결됨" } else { "Hera" }));
    });
}

/// 알림 1장 (kind = recv | sent | fail | link | pair | copy | conn | drop | talk) → 노치 알림 (W3). 전체 화면 중엔 노치가 쌓아 뒀다가 끝나면 보인다.
pub fn toast(app: &AppHandle, kind: &str, title: &str, sub: &str) {
    toast_with(app, kind, title, sub, "");
}

/// key: recv = 받은 파일 경로(열기) · pair = "link" | "people"(답할 곳)
pub fn toast_with(_app: &AppHandle, kind: &str, title: &str, sub: &str, key: &str) {
    // 알림은 Hera 화면이 다 켜졌을 때만 (--headless · --overlay 는 ARA 가 제어 통로 이벤트로 알린다)
    if crate::SHELL.load(Ordering::Relaxed) {
        crate::watch::notch_alert(kind, title, sub, key, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn green_dot_on_the_icon() {
        let (w, h) = (32u32, 32u32);
        let base = vec![200u8; (w * h * 4) as usize];
        let px = dot_rgba(&base, w, h);
        let at = |x: u32, y: u32| &px[((y * w + x) * 4) as usize..((y * w + x) * 4 + 4) as usize];
        assert_eq!(at(24, 24), [0x6c, 0xcb, 0x5f, 0xff]); // 점 가운데
        assert_eq!(at(4, 4), [200, 200, 200, 200]); // 아이콘 나머지는 그대로
        assert_eq!(at(24, 16)[3], 0); // 점 둘레는 투명
    }
}
