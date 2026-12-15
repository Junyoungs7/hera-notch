// 파일 끌기: 흔들면 받침(선반 · 맥으로), 맥 쪽 가장자리로 가면 포탈. 창 = `drag` 오버레이 하나 (숨겨 두고, 끌 때만 그 모니터를 덮는다).
// OS 에 '파일을 끄는 중' 신호는 없다 → 시험(probe): Hera 밖에서 누른 채 끌기 시작하면 오버레이를 보이고 커서 둘레 작은 칸만 입력을 받게 한다.
//   OLE 파일 드래그면 그 칸 위에서 DragEnter(경로 있음)가 오고 창 이벤트(lib.rs start_overlay)가 drag_file 로 알려 준다 → 파일 끌기 확정, 칸은 바로 치운다.
//   0.4초 안에 안 오면(글자 고르기 · 창 옮기기 등) 오버레이를 숨기고 그 끌기는 잊는다. 창 옮기기(GUI_INMOVESIZE)는 시험도 안 한다.
// 확정 뒤: 좌우 흔들기(0.8초 안에 방향 2번, 한 번에 25 논리 px 넘게 — 시험 중 움직임도 센다) → 'pad-show', 맥과 이어진 가장자리 구간 근처 → 'portal' (가까울수록 커짐).
// 놓기: 받침 = 오버레이 웹뷰의 네이티브 드롭, 가장자리 = edge.rs 띠 → 'portal-drop' (JS 가 빨려 들어가는 애니메이션 뒤 보냄).
// 보낼 사람(people.rs)이 켜져 있으면 (시안 people):
//   가장자리로 가면 'gates' (사람 수만큼 세로로 둥근 포탈 — 큰 맥 포탈 대신).
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::json;
use tauri::{AppHandle, Emitter};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::*;

/// 포탈이 열리기 시작하는 거리 · 다 열리는 거리 (논리 px, 가장자리에서)
pub const PORTAL_FAR: f64 = 220.0;
pub const PORTAL_NEAR: f64 = 50.0;
const PROBE: f64 = 48.0; // 시험 칸 (논리 px)
const PROBE_MS: u64 = 400;
/// 사람 포탈이 열리는/닫히는 가장자리 거리 (논리 px)
const GATES_ON: f64 = 90.0;
const GATES_OFF: f64 = 260.0;

static HWND_DRAG: AtomicIsize = AtomicIsize::new(0);
/// JS 가 DragEnter(경로 있음)를 봤다
static FILE_OK: AtomicBool = AtomicBool::new(false);
/// 맥과 이어진 가장자리 구간 (윈도우 방향, [x, y, w, h] 두께 0, 물리 px) — link::update_edges 가 갱신
/// (방향, 가장자리 구간 [x, y, w, h], 그 구간 기기 이름)
static SEGS: Mutex<Vec<(String, [f64; 4], String)>> = Mutex::new(Vec::new());

pub fn set_hwnd(h: isize) {
    HWND_DRAG.store(h, Ordering::Relaxed);
}

pub fn set_segs(segs: Vec<(String, [f64; 4], String)>) {
    *SEGS.lock().unwrap() = segs;
}

/// 끌면서 좌우로 흔들기: 0.8초 안에 방향 바뀜 ≥ 2번(좌·우·좌), 한 구간 이동 > min_travel.
/// ponytail: 0.2.2 까지 0.7초·3번 — 실기에서 흔들어도 안 떴다(2026-12-02). 너무 쉽게 뜨면 여기 두 값을 올린다
#[derive(Default)]
pub struct DragShake {
    xs: std::collections::VecDeque<(u64, i32)>,
}

impl DragShake {
    pub fn push(&mut self, t: u64, x: i32, min_travel: i32) -> bool {
        self.xs.push_back((t, x));
        while self.xs.front().is_some_and(|p| t.saturating_sub(p.0) > 800) {
            self.xs.pop_front();
        }
        let (mut flips, mut dir, mut anchor) = (0, 0, self.xs.front().map_or(x, |p| p.1));
        for &(_, px) in &self.xs {
            let d = px - anchor;
            if d.abs() > min_travel {
                if dir != 0 && d.signum() != dir {
                    flips += 1;
                }
                dir = d.signum();
                anchor = px;
            }
        }
        flips >= 2
    }
}

/// 가장자리 구간까지 (안쪽으로의 거리, 가장자리 위의 가장 가까운 점). 구간 옆(±40px 밖)이면 None
pub fn seg_dist(side: &str, e: [f64; 4], x: f64, y: f64) -> Option<(f64, (f64, f64))> {
    let m = 40.0;
    match side {
        "right" | "left" => {
            if y < e[1] - m || y > e[1] + e[3] + m {
                return None;
            }
            let d = if side == "right" { e[0] - x } else { x - e[0] };
            Some((d.max(0.0), (e[0], y.max(e[1]).min(e[1] + e[3]))))
        }
        _ => {
            if x < e[0] - m || x > e[0] + e[2] + m {
                return None;
            }
            let d = if side == "down" { e[1] - y } else { y - e[1] };
            Some((d.max(0.0), (x.max(e[0]).min(e[0] + e[2]), e[1])))
        }
    }
}

/// 포탈 크기 0..1: PORTAL_FAR 에서 열리기 시작해 PORTAL_NEAR 안이면 다 열림 (배율 s)
pub fn portal_k(d: f64, s: f64) -> f64 {
    ((PORTAL_FAR * s - d) / ((PORTAL_FAR - PORTAL_NEAR) * s)).clamp(0.0, 1.0)
}

/// 가장 가까운 포탈 (방향, k, 가장자리 점)
/// 가장 가까운 포탈 (방향, k, 가장자리 점, 기기 이름)
fn nearest_portal(x: f64, y: f64, s: f64) -> Option<(String, f64, (f64, f64), String)> {
    SEGS.lock().unwrap().iter().filter_map(|(side, e, n)| seg_dist(side, *e, x, y).map(|(d, p)| (side.clone(), portal_k(d, s), p, n.clone()))).max_by(|a, b| a.1.total_cmp(&b.1))
}

enum St {
    Idle,
    /// 시험 중 (시작 시각)
    Probe(Instant),
    /// 파일 끌기 확정 (받침 보였나)
    File(bool),
    /// 파일 끌기 아님 — 단추를 뗄 때까지 무시
    Not,
}

pub struct Drag {
    st: St,
    mon: [f64; 4],
    s: f64,
    shake: DragShake,
    last: (i64, i64, i64),
    probe: Option<[f64; 4]>,
    /// 이번 끌기: 켜진 사람이 있나 · 사람 포탈
    people: bool,
    gates: bool,
}

impl Default for Drag {
    fn default() -> Self {
        Drag { st: St::Idle, mon: [0.0; 4], s: 1.0, shake: DragShake::default(), last: (i64::MIN, 0, 0), probe: None, people: false, gates: false }
    }
}

/// 앞 창이 창 옮기기·크기 바꾸기 중인가 (그 끌기는 파일이 아니다)
pub(crate) fn moving_window() -> bool {
    unsafe {
        let mut gi = GUITHREADINFO { cbSize: std::mem::size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        let tid = GetWindowThreadProcessId(GetForegroundWindow(), None);
        GetGUIThreadInfo(tid, &mut gi).is_ok() && gi.flags.0 & GUI_INMOVESIZE.0 != 0
    }
}

fn show(mon: [f64; 4]) {
    let h = HWND(HWND_DRAG.load(Ordering::Relaxed) as _);
    unsafe {
        // 높이 -1px: 모니터를 꽉 채운 최상위 창은 셸이 '전체화면 앱'으로 본다
        let _ = SetWindowPos(h, Some(HWND_TOPMOST), mon[0] as i32, mon[1] as i32, mon[2] as i32, mon[3] as i32 - 1, SWP_NOACTIVATE | SWP_SHOWWINDOW);
    }
}

pub fn hide() {
    let h = HWND(HWND_DRAG.load(Ordering::Relaxed) as _);
    unsafe {
        let _ = ShowWindow(h, SW_HIDE);
    }
}

/// JS: 시험 칸에서 DragEnter(경로 있음)
#[tauri::command]
pub fn drag_file() {
    FILE_OK.store(true, Ordering::Relaxed);
}

/// JS: 보이는 포탈 위에서 놓았다 (오버레이가 받은 드롭) → 커서 자리에서 가장 가까운 맥 가장자리 띠로 보낸다.
/// 다 열린 포탈 그림이 가장자리에서 안쪽 104 논리 px 까지 → 140 논리 px 까지 받는다.
#[tauri::command]
pub fn portal_drop_here(paths: Vec<String>) -> bool {
    let mut p = windows::Win32::Foundation::POINT::default();
    if unsafe { GetCursorPos(&mut p) }.is_err() {
        return false;
    }
    let s = crate::watch::scale_at(p.x, p.y);
    crate::edge::drop_near(paths, (p.x, p.y), (140.0 * s) as i32)
}

/// JS: 끝 애니메이션까지 다 했다 → 숨김
#[tauri::command]
pub fn drag_hide() {
    hide();
}

impl Drag {
    /// 시험 칸 (오버레이 클라이언트 기준 물리 px) — watch 루프 히트테스트가 `drag` 모양에 더한다
    pub fn probe(&self) -> Option<[f64; 4]> {
        self.probe
    }

    /// watch 루프 30Hz. file_drag = Hera 밖에서 누른 채 8 논리 px 넘게 끔, lb = 왼쪽 단추, t = ms
    pub fn tick(&mut self, app: &AppHandle, pt: (i32, i32), lb: bool, file_drag: bool, t: u64, mon: Option<([f64; 4], f64)>) {
        if HWND_DRAG.load(Ordering::Relaxed) == 0 {
            return;
        }
        if !lb {
            if matches!(self.st, St::Probe(_)) {
                hide();
            }
            if matches!(self.st, St::File(_)) {
                let _ = app.emit_to("drag", "drag-end", ());
                // 안전망: JS 가 숨기지 못했으면 3초 뒤 (그 사이 새 끌기가 시작되지 않았으면)
                let h = HWND_DRAG.load(Ordering::Relaxed);
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_secs(3));
                    if !crate::watch::left_down() && h != 0 {
                        hide();
                    }
                });
            }
            self.gates = false;
            self.st = St::Idle;
            self.probe = None;
            return;
        }
        let (x, y) = (pt.0 as f64, pt.1 as f64);
        let s = self.s;
        let around = |m: [f64; 4]| [x - m[0] - PROBE * s / 2.0, y - m[1] - PROBE * s / 2.0, PROBE * s, PROBE * s];
        match self.st {
            St::Idle if file_drag => {
                let Some((m, sc)) = mon else { return };
                if moving_window() {
                    self.st = St::Not;
                    return;
                }
                FILE_OK.store(false, Ordering::Relaxed);
                (self.mon, self.s, self.shake, self.last) = (m, sc, DragShake::default(), (i64::MIN, 0, 0));
                self.gates = false;
                self.people = crate::people::online_count(app) > 0;
                self.probe = Some(around(m));
                show(m);
                let _ = app.emit_to("drag", "drag-start", json!({ "scale": sc }));
                self.st = St::Probe(Instant::now());
            }
            St::Probe(since) => {
                // 시험 중 흔든 것도 센다 — 확정을 기다리는 동안 흔들기 앞부분을 잃지 않게
                self.shake.push(t, pt.0, (25.0 * s) as i32);
                if FILE_OK.load(Ordering::Relaxed) {
                    self.probe = None;
                    self.st = St::File(false);
                    crate::log_to("drag.log", &format!("file drag ok after {}ms", since.elapsed().as_millis()));
                } else if since.elapsed() > Duration::from_millis(PROBE_MS) {
                    self.probe = None;
                    hide();
                    self.st = St::Not;
                    crate::log_to("drag.log", "probe timeout (not a file drag)");
                } else {
                    self.probe = Some(around(self.mon));
                }
            }
            St::File(pad) => {
                let local = |p: (f64, f64)| ((p.0 - self.mon[0]) / s, (p.1 - self.mon[1]) / s);
                let m = self.mon;
                // 가장자리 사람 포탈 (켜진 사람이 있을 때): 기기와 이어지지 않은 쪽 끝에만 (오른쪽 먼저, 아니면 왼쪽).
                // 양쪽 다 기기와 이어져 있으면 열지 않는다 — 기기 포탈을 가리지 않게 (사람은 받침으로)
                let linked = |side: &str| SEGS.lock().unwrap().iter().any(|(s, _, _)| s == side);
                let free = if !linked("right") { Some(false) } else if !linked("left") { Some(true) } else { None };
                if let (true, Some(left)) = (self.people, free) {
                    let d = if left { x - m[0] } else { m[0] + m[2] - x };
                    let want = d < if self.gates { GATES_OFF } else { GATES_ON } * s;
                    if want != self.gates {
                        self.gates = want;
                        let _ = app.emit_to("drag", "gates", json!({ "on": want, "side": if left { "left" } else { "right" }, "y": local((x, y)).1, "mac": false }));
                    }
                }
                // 사람 포탈이 열려 있으면 큰 맥 포탈은 열지 않는다 (맥도 그 줄에 있다)
                let portal = if self.gates { None } else { nearest_portal(x, y, s) };
                if !pad && self.shake.push(t, pt.0, (25.0 * s) as i32) {
                    self.st = St::File(true);
                    let (lx, ly) = local((x, y));
                    crate::log_to("drag.log", "pad-show");
                    let _ = app.emit_to("drag", "pad-show", json!({ "x": lx, "y": ly, "mac": crate::link::files_connected().is_some(), "to": portal.as_ref().map(|p| local(p.2)) }));
                }
                // 포탈: 바뀔 때만 (k 는 2% 단위)
                let k = portal.as_ref().map_or(0.0, |p| p.1);
                let key = ((k * 50.0).round() as i64, y as i64 / 4, x as i64 / 4);
                if key != self.last && (k > 0.0 || self.last.0 > 0) {
                    self.last = key;
                    let at = portal.as_ref().map(|p| local(p.2)).unwrap_or((0.0, 0.0));
                    let _ = app.emit_to("drag", "portal", json!({ "k": k, "side": portal.as_ref().map_or("right", |p| p.0.as_str()), "x": at.0, "y": at.1, "name": portal.as_ref().map_or("", |p| p.3.as_str()) }));
                }
            }
            _ => {}
        }
    }
}

/// 맥에서 받은 파일: 포탈(맥 가장자리로 보냈으면 이어진 그 자리, 아니면 트레이 아이콘 위)이 열리고 파일이 나와 트레이 아이콘으로 (시안 recv-portal).
/// edge = 이어진 PC 가장자리 점(물리 px)과 PC 쪽 방향. 오버레이가 끌기에 쓰이는 중이면 false → 애니메이션 없이.
pub fn recv_portal(app: &AppHandle, edge: Option<(f64, f64, &str)>, name: &str) -> bool {
    let h = HWND(HWND_DRAG.load(Ordering::Relaxed) as _);
    if h.0.is_null() || unsafe { IsWindowVisible(h) }.as_bool() || crate::watch::left_down() {
        return false;
    }
    let tray = app.tray_by_id("main").and_then(|t| t.rect().ok().flatten()).map(|r| {
        let (p, z) = (r.position.to_physical::<f64>(1.0), r.size.to_physical::<f64>(1.0));
        (p.x + z.width / 2.0, p.y + z.height / 2.0)
    });
    // 가장자리 점은 모니터 경계 위 → 1px 안쪽으로
    let anchor = match edge {
        Some((x, y, side)) => match side {
            "right" => (x - 1.0, y),
            "down" => (x, y - 1.0),
            _ => (x, y),
        },
        None => match tray {
            Some(t) => t,
            None => return false,
        },
    };
    let inside = |p: (f64, f64), m: &[f64; 4]| p.0 >= m[0] && p.0 < m[0] + m[2] && p.1 >= m[1] && p.1 < m[1] + m[3];
    let Some((_, m, s, _)) = crate::watch::monitors().into_iter().find(|(_, m, _, _)| inside(anchor, m)) else { return false };
    let local = |p: (f64, f64)| ((p.0 - m[0]) / s, (p.1 - m[1]) / s);
    // ponytail: 트레이가 다른 모니터면 이 모니터 오른쪽 아래 모서리로 날아간다 (창은 모니터 하나만 덮는다)
    let to = tray.filter(|t| inside(*t, &m)).map(local).unwrap_or((m[2] / s - 28.0, m[3] / s - 24.0));
    let at = local(anchor);
    show(m);
    app.emit_to("drag", "recv-portal", json!({ "edge": edge.map(|e| e.2), "x": at.0, "y": at.1, "to": [to.0, to.1], "name": name })).is_ok()
}

/// edge.rs 띠에 놓음 → 오버레이가 빨려 들어가는 애니메이션 뒤 보낸다 (오버레이가 안 보이면 false → 바로 보내기)
pub fn portal_drop(app: &AppHandle, paths: &[String], mac_side: &str, pos: f64, pt: (i32, i32)) -> bool {
    let h = HWND(HWND_DRAG.load(Ordering::Relaxed) as _);
    if h.0.is_null() || !unsafe { IsWindowVisible(h) }.as_bool() {
        return false;
    }
    let mut r = windows::Win32::Foundation::RECT::default();
    let _ = unsafe { GetWindowRect(h, &mut r) };
    let s = crate::watch::scale_at(pt.0, pt.1);
    app.emit_to("drag", "portal-drop", json!({ "paths": paths, "edge": mac_side, "pos": pos, "x": (pt.0 - r.left) as f64 / s, "y": (pt.1 - r.top) as f64 / s })).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drag_shake_needs_two_quick_flips() {
        // 70ms 마다 좌우 80px → 0.8초 안에 2번 넘게 바뀜
        let mut s = DragShake::default();
        let fired = (0..12u64).any(|i| s.push(i * 70, if i % 2 == 0 { 500 } else { 580 }, 25));
        assert!(fired);
        // 한 방향으로 쭉 (파일을 옮기는 보통 끌기)
        let mut s = DragShake::default();
        assert!(!(0..30u64).any(|i| s.push(i * 33, 100 + i as i32 * 30, 25)));
        // 작은 떨림 (±10px)
        let mut s = DragShake::default();
        assert!(!(0..30u64).any(|i| s.push(i * 33, if i % 2 == 0 { 500 } else { 520 }, 25)));
        // 느린 왕복 (0.5초마다) — 0.8초 안에 2번이 안 된다
        let mut s = DragShake::default();
        assert!(!(0..20u64).any(|i| s.push(i * 500, if i % 2 == 0 { 500 } else { 600 }, 25)));
        // 배율 2 = 50px 문턱: 40px 흔들기는 안 됨
        let mut s = DragShake::default();
        assert!(!(0..12u64).any(|i| s.push(i * 70, if i % 2 == 0 { 500 } else { 540 }, 50)));
    }

    #[test]
    fn portal_grows_with_proximity() {
        assert_eq!(portal_k(300.0, 1.0), 0.0);
        assert_eq!(portal_k(220.0, 1.0), 0.0);
        assert!((portal_k(135.0, 1.0) - 0.5).abs() < 1e-9);
        assert_eq!(portal_k(50.0, 1.0), 1.0);
        assert_eq!(portal_k(0.0, 1.0), 1.0);
        // 배율 1.5 = 물리 px 도 1.5배
        assert_eq!(portal_k(75.0, 1.5), 1.0);
        assert_eq!(portal_k(330.0, 1.5), 0.0);
    }

    #[test]
    fn distance_to_linked_edge_segments() {
        // 오른쪽 가장자리 아래 절반만 맥과 이어짐 (1920×1080)
        let e = [1920.0, 540.0, 0.0, 540.0];
        assert_eq!(seg_dist("right", e, 1900.0, 800.0), Some((20.0, (1920.0, 800.0))));
        assert_eq!(seg_dist("right", e, 1900.0, 520.0).map(|r| r.1), Some((1920.0, 540.0))); // 구간 바로 위 (40px 안) → 끝점
        assert_eq!(seg_dist("right", e, 1900.0, 300.0), None); // 이어지지 않은 위 절반
        // 왼쪽 · 위 · 아래
        assert_eq!(seg_dist("left", [-1920.0, 0.0, 0.0, 1080.0], -1800.0, 10.0).unwrap().0, 120.0);
        assert_eq!(seg_dist("up", [0.0, 0.0, 1920.0, 0.0], 960.0, 30.0).unwrap(), (30.0, (960.0, 0.0)));
        assert_eq!(seg_dist("down", [0.0, 1080.0, 1920.0, 0.0], 100.0, 1000.0).unwrap(), (80.0, (100.0, 1080.0)));
        // 안쪽 50px → 포탈 다 열림
        assert_eq!(portal_k(seg_dist("right", e, 1871.0, 900.0).unwrap().0, 1.0), 1.0);
    }
}
