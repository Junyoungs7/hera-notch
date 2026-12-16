// Hera 입력 엔진 (Deskflow 대신). 중심 PC 만 마우스·키보드를 잡고, 이어진 기기(노트북 · 맥)는 받아서 넣기만 한다.
// 규격: docs/hera-link-protocol.md 8장 (enter · leave · m · b · w · k · clip). 메시지는 link_files 암호 채널로.
// 중심은 가상 커서를 그 기기 좌표로 들고 있다가, 돌아오는 가장자리 구간에 닿으면 데려온다 (Deskflow 서버와 같은 방식).
// 가장자리 구간 = link_layout 의 Seg (설정 캔버스 배치). 기기 좌표 = 그 기기가 알려 준 모니터 (윈도우 물리 px · 맥 포인트).
use crate::link_layout::{opposite_side, Seg};

/// 두 번 툭 넘어가기(0.2.6, deskflow switchDoubleTap 처럼): 가장자리에 닿고 → 살짝 물러났다가 → 처음 닿은 때부터 이 시간 안에 다시 닿아야 넘어간다.
/// 1.0.4: 설정 스위치 store `link.tap`(기본 켬) · 0.5 → 0.4초
pub const DOUBLE_TAP_MS: u64 = 400;

/// 두 번 툭: 처음 닿은 가장자리(key = "기기:방향", 돌아올 때는 "back:기기:방향") · 시각(ms) · 그 뒤 가장자리에서 물러났나
#[derive(Debug, Default, Clone)]
pub struct Tap {
    key: String,
    at: u64,
    away: bool,
}

/// 중심 PC 의 라우터: 지금 커서가 어디 있나 + 가장자리 판정 (플랫폼 코드 없음 — 시험)
#[derive(Debug, Default)]
pub struct Router {
    /// 이 PC 경계 상자 [l, t, r, b] (물리 px, r·b 는 끝 바깥)
    pub win: [f64; 4],
    /// 이어진(입력을 받을 수 있는) 기기 구간만
    pub segs: Vec<Seg>,
    /// 기기 id → 그 기기 경계 상자 [l, t, r, b]
    pub devs: Vec<(String, [f64; 4])>,
    /// None = 이 PC, Some((기기, 가상 커서 x, y))
    pub at: Option<(String, f64, f64)>,
    /// 0 = 닿으면 바로 넘어감(기본), 그 밖 = 두 번 툭(ms 안에 다시 닿아야)
    pub tap_ms: u64,
    pub tap: Option<Tap>,
}

#[derive(Debug, PartialEq)]
pub enum Act {
    /// 이 PC 에서 그대로
    Pass,
    /// 기기로 넘어감: 그 기기 좌표
    Enter { dev: String, x: f64, y: f64 },
    /// 기기 안에서 움직임
    Move { dev: String, x: f64, y: f64 },
    /// 이 PC 로 돌아옴: 이 PC 좌표
    Leave { dev: String, x: f64, y: f64 },
    /// 두 번 툭: 처음 닿음 — 넘어가지 않고 그 가장자리에 빛만(이 PC 좌표, 방향)
    Arm { side: String, x: f64, y: f64 },
}

fn frac(v: f64, a: f64, b: f64) -> f64 {
    if b - a <= 0.0 { 0.0 } else { (v - a) / (b - a) * 100.0 }
}

/// % 구간 a → % 구간 b 로 같은 비율
fn remap(p: f64, from: (f64, f64), to: (f64, f64)) -> f64 {
    let t = if from.1 - from.0 <= 0.0 { 0.0 } else { ((p - from.0) / (from.1 - from.0)).clamp(0.0, 1.0) };
    to.0 + t * (to.1 - to.0)
}

/// 경계 상자 bb 의 side 가장자리, 그 가장자리 위 p% 자리 (안쪽 in px)
fn on_side(bb: [f64; 4], side: &str, p: f64, inset: f64) -> (f64, f64) {
    let (x, y) = (bb[0] + p / 100.0 * (bb[2] - bb[0]), bb[1] + p / 100.0 * (bb[3] - bb[1]));
    match side {
        "left" => (bb[0] + inset, y),
        "right" => (bb[2] - 1.0 - inset, y),
        "up" => (x, bb[1] + inset),
        _ => (x, bb[3] - 1.0 - inset),
    }
}

impl Router {
    fn dev_bb(&self, id: &str) -> Option<[f64; 4]> {
        self.devs.iter().find(|d| d.0 == id).map(|d| d.1)
    }

    /// 두 번 툭 판정: 넘어가도 되면 true. 처음 닿음(또는 시간이 지나 다시 처음)이면 Some(false) 를 돌려 빛을 켜게, 닿은 채 머무르면 None.
    fn tapped(&mut self, key: String, now: u64) -> Option<bool> {
        if self.tap_ms == 0 {
            return Some(true);
        }
        match &self.tap {
            Some(t) if t.key == key && t.away && now.saturating_sub(t.at) <= self.tap_ms => {
                self.tap = None;
                Some(true)
            }
            Some(t) if t.key == key && !t.away => None, // 닿은 채 밀고 있음 — 물러나야 두 번째로 친다
            _ => {
                self.tap = Some(Tap { key, at: now, away: false });
                Some(false)
            }
        }
    }

    /// 가장자리에서 떨어진 움직임 — 두 번 툭의 "물러남"
    fn away(&mut self) {
        if let Some(t) = self.tap.as_mut() {
            t.away = true;
        }
    }

    /// 이 PC 에서 커서가 (x, y) 로(now = ms): 가장자리 구간에 닿았으면 그 기기로(두 번 툭이면 두 번째에)
    pub fn local(&mut self, x: f64, y: f64, now: u64) -> Act {
        let w = self.win;
        for g in &self.segs {
            let (hit, p) = match g.side.as_str() {
                "right" => (x >= w[2] - 1.0, frac(y, w[1], w[3])),
                "left" => (x <= w[0], frac(y, w[1], w[3])),
                "up" => (y <= w[1], frac(x, w[0], w[2])),
                _ => (y >= w[3] - 1.0, frac(x, w[0], w[2])),
            };
            if !hit || p < g.win.0 || p > g.win.1 {
                continue;
            }
            let Some(bb) = self.dev_bb(&g.dev) else { continue };
            let (dev, side) = (g.dev.clone(), g.side.clone());
            let (dx, dy) = on_side(bb, opposite_side(&side), remap(p, g.win, g.mac), 0.0);
            match self.tapped(format!("{dev}:{side}"), now) {
                Some(true) => {}
                Some(false) => return Act::Arm { side, x, y },
                None => return Act::Pass,
            }
            self.at = Some((dev.clone(), dx, dy));
            return Act::Enter { dev, x: dx, y: dy };
        }
        self.away();
        Act::Pass
    }

    /// 기기에 있는 동안 마우스가 (dx, dy) 만큼: 돌아오는 구간 밖으로 나가면 이 PC 로(두 번 툭이면 두 번째에), 아니면 기기 안에 가둔다
    pub fn remote(&mut self, dx: f64, dy: f64, now: u64) -> Act {
        let Some((dev, x, y)) = self.at.clone() else { return Act::Pass };
        let Some(bb) = self.dev_bb(&dev) else {
            self.at = None;
            return Act::Leave { dev, x: (self.win[0] + self.win[2]) / 2.0, y: (self.win[1] + self.win[3]) / 2.0 };
        };
        let (nx, ny) = (x + dx, y + dy);
        // 기기 경계 상자 밖으로 나간 방향 (기기 기준)
        let out = if nx < bb[0] {
            Some(("left", frac(ny, bb[1], bb[3])))
        } else if nx > bb[2] - 1.0 {
            Some(("right", frac(ny, bb[1], bb[3])))
        } else if ny < bb[1] {
            Some(("up", frac(nx, bb[0], bb[2])))
        } else if ny > bb[3] - 1.0 {
            Some(("down", frac(nx, bb[0], bb[2])))
        } else {
            None
        };
        if let Some((side, p)) = out {
            // 기기 쪽 side 가장자리 = 이 PC 의 반대쪽 구간
            if let Some(g) = self.segs.iter().find(|g| g.dev == dev && opposite_side(&g.side) == side && p >= g.mac.0 && p <= g.mac.1) {
                let (lx, ly) = on_side(self.win, &g.side, remap(p, g.mac, g.win), 1.0);
                if self.tapped(format!("back:{dev}:{side}"), now) == Some(true) {
                    self.at = None;
                    return Act::Leave { dev, x: lx, y: ly };
                }
            }
        } else {
            self.away();
        }
        let (cx, cy) = (nx.min(bb[2] - 1.0).max(bb[0]), ny.min(bb[3] - 1.0).max(bb[1]));
        self.at = Some((dev.clone(), cx, cy));
        Act::Move { dev, x: cx, y: cy }
    }
}

/// 키 메시지: 윈도우 스캔코드(확장키는 0xE000 더함) + 가상 키 (한/영 · 한자는 가상 키로 넣는다)
pub fn key_msg(sc: u32, extended: bool, vk: u32, down: bool) -> serde_json::Value {
    serde_json::json!({ "t": "k", "sc": (sc & 0xFF) | if extended { 0xE000 } else { 0 }, "vk": vk, "d": down })
}

/// 한/영 · 한자 · 오른쪽 Alt 가상 키 (기록할 키)
pub const IME_VKS: [u32; 3] = [0x15, 0x19, 0xA5];

/// 받는 쪽에서 한/영(0x15) · 한자(0x19)를 넣을 값 = (가상 키, 스캔, 확장). 가상 키와 원래 스캔 코드를 같이 넣어
/// 진짜로 누른 것과 같은 메시지가 되게 한다 — 1.0.4 까지는 가상 키만(스캔 0) 넣어 WebView2 입력칸(새 Outlook · Teams · 헤라 창)이 무시했다.
/// 가상 키가 있으니 받는 PC 의 키보드 종류(오른쪽 Alt 가 한/영인지)와 상관없다. 스캔이 없으면 한/영 · 한자 키 자리(0x72 · 0x71, 확장)
pub fn ime_key(sc: u32, vk: u32) -> Option<(u16, u16, bool)> {
    let spare = match vk {
        0x15 => 0x72,
        0x19 => 0x71,
        _ => return None,
    };
    Some(if sc & 0xFF == 0 { (vk as u16, spare, true) } else { (vk as u16, (sc & 0xFF) as u16, sc & 0xE000 != 0) })
}

#[cfg(windows)]
pub use win::*;

#[cfg(windows)]
mod win {
    use super::{Act, Router};
    use serde_json::{json, Value};
    use std::collections::HashSet;
    use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
    use std::sync::mpsc::{channel, Receiver, Sender};
    use std::sync::{Mutex, OnceLock};
    use windows::core::w;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    use windows::Win32::UI::WindowsAndMessaging::*;

    pub enum Out {
        /// 기기에게 메시지 (마우스 이동은 보내는 스레드가 묶는다)
        To(String, Value),
    }

    struct State {
        r: Router,
        /// 기기에 있는 동안 커서를 세워 두는 자리 (주 모니터 가운데)
        park: (i32, i32),
        /// 이 PC 에서 눌린 채 넘어간 키 (뗄 때는 이 PC 로 흘려보낸다 — 이 PC 에서 키가 눌린 채 남지 않게)
        local_down: HashSet<u32>,
        buttons: u8,
        /// 한/영 키를 맥에서 입력 소스 전환으로 (기기가 맥일 때)
        mac_devs: Vec<String>,
    }

    static ST: Mutex<Option<State>> = Mutex::new(None);
    static OUT: OnceLock<Mutex<Sender<Out>>> = OnceLock::new();
    static HOST: AtomicIsize = AtomicIsize::new(0);
    static HIDER: AtomicIsize = AtomicIsize::new(0);
    static HOOKED: AtomicBool = AtomicBool::new(false);
    pub static REMOTE: AtomicBool = AtomicBool::new(false);
    const WM_HOOKS: u32 = WM_APP + 11; // wParam 1 = 훅 걸기, 0 = 풀기
    const WM_HIDE: u32 = WM_APP + 12; // wParam 1 = 커서 숨김 창 보이기 (lParam = 자리), 0 = 숨기기
    type Cb = Box<dyn Fn(Event) + Send + Sync>;
    static ON: OnceLock<Cb> = OnceLock::new();

    /// 위층(link.rs)에 알릴 일
    pub enum Event {
        /// 기기로 넘어감 (기기, 그 기기 좌표) · 돌아옴 (기기, 이 PC 좌표)
        Crossed { dev: String, enter: bool, x: i32, y: i32 },
        /// 맥에 있을 때 한/영
        Hangul { dev: String },
        /// 두 번 툭: 처음 닿은 가장자리(이 PC 좌표) — 그 끝에 얇은 빛
        Armed { side: String, x: i32, y: i32 },
        /// 모니터 구성이 바뀜 (도킹 · 해상도) — 배치 · 커서 세울 자리 다시
        Display,
    }

    fn out(m: Out) {
        if let Some(tx) = OUT.get() {
            let _ = tx.lock().unwrap().send(m);
        }
    }

    fn post(msg: u32, wp: usize, lp: isize) {
        let h = HOST.load(Ordering::Relaxed);
        if h != 0 {
            unsafe {
                let _ = PostMessageW(Some(HWND(h as _)), msg, WPARAM(wp), LPARAM(lp));
            }
        }
    }

    /// 라우터를 새 배치로 (기기 연결 · 모니터 · 배치가 바뀔 때). 기기가 하나도 없으면 훅을 푼다.
    /// 지금 넘어가 있는 기기가 빠졌으면 이 PC 로 데려온다.
    pub fn set_plan(win: [f64; 4], segs: Vec<crate::link_layout::Seg>, devs: Vec<(String, [f64; 4])>, mac_devs: Vec<String>, park: (i32, i32), tap_ms: u64) {
        let need = !segs.is_empty();
        let mut back = None;
        {
            let mut g = ST.lock().unwrap();
            // 기기가 빠졌거나 그 기기로 돌아올 구간이 없으면 이 PC 로 데려온다 (갇히지 않게)
            let at = g.as_ref().and_then(|s| s.r.at.clone()).filter(|(d, _, _)| devs.iter().any(|x| &x.0 == d) && segs.iter().any(|x| &x.dev == d));
            if g.as_ref().and_then(|s| s.r.at.as_ref()).is_some() && at.is_none() {
                back = g.as_ref().and_then(|s| s.r.at.as_ref().map(|a| a.0.clone()));
            }
            let (local_down, buttons) = g.take().map(|s| (s.local_down, s.buttons)).unwrap_or_default();
            let tap = g.as_ref().and_then(|s| s.r.tap.clone()).filter(|_| tap_ms > 0);
            *g = Some(State { r: Router { win, segs, devs, at, tap_ms, tap }, park, local_down, buttons, mac_devs });
        }
        if let Some(dev) = back {
            come_back(&dev, park.0 as f64, park.1 as f64);
        }
        post(WM_HOOKS, need as usize, 0); // 처리기가 같은 상태면 아무것도 안 한다
    }

    /// 커서가 그 기기에 있으면 이 PC 로 (그 기기가 새 연결로 다시 붙음)
    pub fn home(dev: &str) {
        let park = {
            let mut g = ST.lock().unwrap_or_else(|e| e.into_inner());
            let Some(s) = g.as_mut().filter(|s| s.r.at.as_ref().is_some_and(|a| a.0 == dev)) else { return };
            s.r.at = None;
            s.park
        };
        come_back(dev, park.0 as f64, park.1 as f64);
    }

    /// 이 PC 로 돌아옴 처리 (커서 숨김 풀기 · 그 자리로 커서)
    fn come_back(dev: &str, x: f64, y: f64) {
        REMOTE.store(false, Ordering::Relaxed);
        post(WM_HIDE, 0, 0);
        unsafe {
            let _ = SetCursorPos(x as i32, y as i32);
        }
        out(Out::To(dev.to_string(), json!({ "t": "leave" })));
        if let Some(f) = ON.get() {
            f(Event::Crossed { dev: dev.to_string(), enter: false, x: x as i32, y: y as i32 });
        }
    }

    unsafe extern "system" fn mouse(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if code != HC_ACTION as i32 {
            return CallNextHookEx(None, code, wp, lp);
        }
        let m = &*(lp.0 as *const MSLLHOOKSTRUCT);
        if m.flags & LLMHF_INJECTED != 0 {
            return CallNextHookEx(None, code, wp, lp);
        }
        let msg = wp.0 as u32;
        let mut g = ST.lock().unwrap_or_else(|e| e.into_inner());
        let Some(s) = g.as_mut() else { return CallNextHookEx(None, code, wp, lp) };
        let btn = |b: u8, d: bool| (b, d);
        let press = match msg {
            WM_LBUTTONDOWN => Some(btn(1, true)),
            WM_LBUTTONUP => Some(btn(1, false)),
            WM_RBUTTONDOWN => Some(btn(2, true)),
            WM_RBUTTONUP => Some(btn(2, false)),
            WM_MBUTTONDOWN => Some(btn(3, true)),
            WM_MBUTTONUP => Some(btn(3, false)),
            WM_XBUTTONDOWN | WM_XBUTTONUP => Some(btn(if (m.mouseData >> 16) == XBUTTON1 as u32 { 4 } else { 5 }, msg == WM_XBUTTONDOWN)),
            _ => None,
        };
        if let Some((b, d)) = press {
            if d { s.buttons |= 1 << b } else { s.buttons &= !(1 << b) }
        }
        match &s.r.at {
            None => {
                // 버튼을 누른 채(끌기 — 파일 포탈)는 넘어가지 않는다
                if msg != WM_MOUSEMOVE || s.buttons != 0 {
                    return CallNextHookEx(None, code, wp, lp);
                }
                let act = s.r.local(m.pt.x as f64, m.pt.y as f64, m.time as u64);
                if let Act::Arm { side, x, y } = act {
                    drop(g);
                    if let Some(f) = ON.get() {
                        f(Event::Armed { side, x: x as i32, y: y as i32 });
                    }
                    return CallNextHookEx(None, code, wp, lp);
                }
                if let Act::Enter { dev, x, y } = act {
                    REMOTE.store(true, Ordering::Relaxed);
                    let park = s.park;
                    s.local_down.retain(|vk| GetAsyncKeyState(*vk as i32) as u16 & 0x8000 != 0);
                    drop(g);
                    let _ = SetCursorPos(park.0, park.1);
                    out(Out::To(dev.clone(), json!({ "t": "enter", "x": x.round() as i64, "y": y.round() as i64 })));
                    post(WM_HIDE, 1, ((park.1 as isize) << 32) | (park.0 as u32 as isize));
                    if let Some(f) = ON.get() {
                        f(Event::Crossed { dev, enter: true, x: x as i32, y: y as i32 });
                    }
                    return LRESULT(1);
                }
                CallNextHookEx(None, code, wp, lp)
            }
            Some((dev, _, _)) => {
                let dev = dev.clone();
                if let Some((b, d)) = press {
                    out(Out::To(dev, json!({ "t": "b", "b": b, "d": d })));
                    return LRESULT(1);
                }
                match msg {
                    WM_MOUSEWHEEL => out(Out::To(dev, json!({ "t": "w", "dx": 0, "dy": (m.mouseData >> 16) as i16 }))),
                    WM_MOUSEHWHEEL => out(Out::To(dev, json!({ "t": "w", "dx": (m.mouseData >> 16) as i16, "dy": 0 }))),
                    WM_MOUSEMOVE => {
                        let (dx, dy) = ((m.pt.x - s.park.0) as f64, (m.pt.y - s.park.1) as f64);
                        if dx == 0.0 && dy == 0.0 {
                            return LRESULT(1);
                        }
                        // 버튼을 누른 채면 기기 안에 가둔다 (끌던 것을 놓치지 않게)
                        let held = s.buttons != 0;
                        let act = if held {
                            let r = &mut s.r;
                            let bb = r.devs.iter().find(|d| d.0 == dev).map(|d| d.1);
                            match (bb, r.at.as_mut()) {
                                (Some(bb), Some(a)) => {
                                    a.1 = (a.1 + dx).min(bb[2] - 1.0).max(bb[0]);
                                    a.2 = (a.2 + dy).min(bb[3] - 1.0).max(bb[1]);
                                    Act::Move { dev: dev.clone(), x: a.1, y: a.2 }
                                }
                                _ => Act::Pass,
                            }
                        } else {
                            s.r.remote(dx, dy, m.time as u64)
                        };
                        match act {
                            Act::Move { dev, x, y } => out(Out::To(dev, json!({ "t": "m", "x": x.round() as i64, "y": y.round() as i64 }))),
                            Act::Leave { dev, x, y } => {
                                drop(g);
                                come_back(&dev, x, y);
                                return LRESULT(1);
                            }
                            _ => {}
                        }
                    }
                    _ => {}
                }
                LRESULT(1)
            }
        }
    }

    unsafe extern "system" fn keyboard(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if code != HC_ACTION as i32 {
            return CallNextHookEx(None, code, wp, lp);
        }
        let k = &*(lp.0 as *const KBDLLHOOKSTRUCT);
        if k.flags.0 & LLKHF_INJECTED.0 != 0 {
            return CallNextHookEx(None, code, wp, lp);
        }
        let down = matches!(wp.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
        let mut g = ST.lock().unwrap_or_else(|e| e.into_inner());
        let Some(s) = g.as_mut() else { return CallNextHookEx(None, code, wp, lp) };
        let Some(dev) = s.r.at.as_ref().map(|a| a.0.clone()) else {
            // 이 PC 에서 눌린 키 기억 (넘어간 뒤 떼면 이 PC 로 흘려보내려고)
            if down { s.local_down.insert(k.vkCode) } else { s.local_down.remove(&k.vkCode) };
            return CallNextHookEx(None, code, wp, lp);
        };
        // 이 PC 에서 누른 채 넘어간 키: 반복 누름 · 뗌은 이 PC 로 (상대에는 보내지 않는다)
        if s.local_down.contains(&k.vkCode) {
            if !down {
                s.local_down.remove(&k.vkCode);
            }
            return CallNextHookEx(None, code, wp, lp);
        }
        // 비상 탈출: Scroll Lock 이면 언제든 이 PC 로 (기기가 먹통이어도)
        if k.vkCode == VK_SCROLL.0 as u32 {
            if down {
                let park = s.park;
                s.r.at = None;
                drop(g);
                come_back(&dev, park.0 as f64, park.1 as f64);
            }
            return LRESULT(1);
        }
        let mac = s.mac_devs.contains(&dev);
        drop(g);
        if mac && k.vkCode == VK_HANGUL.0 as u32 {
            // 누르고 있으면 반복 누름이 온다 → 처음 누를 때 한 번만 바꾼다 (여러 번 바뀌지 않게)
            static HELD_HAN: AtomicBool = AtomicBool::new(false);
            if !down {
                HELD_HAN.store(false, Ordering::Relaxed);
            } else if !HELD_HAN.swap(true, Ordering::Relaxed) {
                if let Some(f) = ON.get() {
                    f(Event::Hangul { dev });
                }
            }
            return LRESULT(1);
        }
        out(Out::To(dev, super::key_msg(k.scanCode, k.flags.0 & LLKHF_EXTENDED.0 != 0, k.vkCode, down)));
        LRESULT(1)
    }

    unsafe extern "system" fn wndproc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        static HOOKS: Mutex<Vec<isize>> = Mutex::new(Vec::new());
        match m {
            WM_HOOKS => {
                let mut hs = HOOKS.lock().unwrap();
                if wp.0 == 1 && hs.is_empty() {
                    let inst = GetModuleHandleW(None).unwrap_or_default();
                    for (id, f) in [(WH_MOUSE_LL, mouse as unsafe extern "system" fn(i32, WPARAM, LPARAM) -> LRESULT), (WH_KEYBOARD_LL, keyboard)] {
                        if let Ok(hk) = SetWindowsHookExW(id, Some(f), Some(inst.into()), 0) {
                            hs.push(hk.0 as isize);
                        }
                    }
                    HOOKED.store(true, Ordering::Relaxed);
                } else if wp.0 == 0 {
                    for hk in hs.drain(..) {
                        let _ = UnhookWindowsHookEx(HHOOK(hk as _));
                    }
                    HOOKED.store(false, Ordering::Relaxed);
                    // 누른 채 끊기면 뗌을 못 본다 → 눌림으로 남으면 다시 이어져도 '끌기 중'이라 안 넘어간다
                    if let Some(s) = ST.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
                        s.buttons = 0;
                    }
                }
                LRESULT(0)
            }
            WM_HIDE => {
                let hider = HWND(HIDER.load(Ordering::Relaxed) as _);
                if wp.0 == 1 {
                    // 커서 자리에 거의 투명한 작은 창 → 그 위에서는 커서 모양이 없다. 그다음 커서를 그 자리로
                    let (x, y) = ((lp.0 & 0xFFFF_FFFF) as u32 as i32, (lp.0 >> 32) as i32);
                    let _ = SetWindowPos(hider, Some(HWND_TOPMOST), x - 40, y - 40, 80, 80, SWP_NOACTIVATE | SWP_SHOWWINDOW);
                    let _ = SetCursorPos(x, y);
                } else {
                    let _ = ShowWindow(hider, SW_HIDE);
                }
                LRESULT(0)
            }
            WM_DISPLAYCHANGE => {
                if let Some(f) = ON.get() {
                    f(Event::Display);
                }
                DefWindowProcW(h, m, wp, lp)
            }
            WM_SETCURSOR if h.0 as isize == HIDER.load(Ordering::Relaxed) => {
                SetCursor(None);
                LRESULT(1)
            }
            _ => DefWindowProcW(h, m, wp, lp),
        }
    }

    /// 지금 넘어갈 수 있는 구간 수 (시험용 — 넘어가기 꺼짐이면 0)
    pub fn seg_count() -> usize {
        ST.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map_or(0, |s| s.r.segs.len())
    }

    /// 두 번 툭 시간(ms, 0 = 끔 · 시험용)
    pub fn tap_ms() -> u64 {
        ST.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map_or(0, |s| s.r.tap_ms)
    }

    /// 이 프로세스가 등록한 raw input 장치 수 (시험용)
    pub fn raw_input_count() -> u32 {
        #[link(name = "user32")]
        extern "system" {
            fn GetRegisteredRawInputDevices(list: *mut std::ffi::c_void, n: *mut u32, size: u32) -> u32;
        }
        let mut n = 0;
        unsafe { GetRegisteredRawInputDevices(std::ptr::null_mut(), &mut n, 16) }; // 16 = sizeof(RAWINPUTDEVICE) x64
        n
    }

    /// 입력 스레드 (훅 · 커서 숨김 창 · 보내는 스레드). on = 넘어감 · 한/영 알림, send = 기기에게 보내기
    pub fn start(on: impl Fn(Event) + Send + Sync + 'static, send: impl Fn(&str, Value) + Send + 'static) {
        if ON.set(Box::new(on)).is_err() {
            return;
        }
        let (tx, rx) = channel::<Out>();
        let _ = OUT.set(Mutex::new(tx));
        std::thread::Builder::new().name("hera-input-send".into()).spawn(move || sender(rx, send)).ok();
        std::thread::Builder::new()
            .name("hera-input".into())
            .spawn(|| unsafe {
                let inst = GetModuleHandleW(None).unwrap_or_default();
                let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: inst.into(), lpszClassName: w!("HeraInput"), ..Default::default() };
                RegisterClassW(&wc);
                let Ok(host) = CreateWindowExW(WINDOW_EX_STYLE(0), w!("HeraInput"), w!(""), WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(inst.into()), None) else { return };
                HOST.store(host.0 as isize, Ordering::Relaxed);
                // 커서 숨김 창: 알파 1 (완전 투명이면 커서가 그 아래 창으로 간다), 작업 표시줄·포커스 없음
                if let Ok(hd) = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED, w!("HeraInput"), w!(""), WS_POPUP, 0, 0, 80, 80, None, None, Some(inst.into()), None) {
                    let _ = SetLayeredWindowAttributes(hd, windows::Win32::Foundation::COLORREF(0), 1, LWA_ALPHA);
                    HIDER.store(hd.0 as isize, Ordering::Relaxed);
                }
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    DispatchMessageW(&msg);
                }
            })
            .ok();
    }

    /// 보내는 스레드: 순서대로, 연달아 온 마우스 이동은 마지막 것만
    fn sender(rx: Receiver<Out>, send: impl Fn(&str, Value)) {
        while let Ok(first) = rx.recv() {
            let mut batch = vec![first];
            batch.extend(rx.try_iter());
            for (i, Out::To(dev, v)) in batch.iter().enumerate() {
                let is_move = v["t"] == "m";
                // 한/영 · 한자 · 오른쪽 Alt 가 무엇으로 나가는지 (실기에서 어디서 막히는지 보려고 — 누를 때만)
                if v["t"] == "k" && v["d"] == true && v["vk"].as_u64().is_some_and(|k| super::IME_VKS.contains(&(k as u32))) {
                    crate::log_to("input.log", &format!("보냄 vk {:#x} sc {:#x}", v["vk"].as_u64().unwrap_or(0), v["sc"].as_u64().unwrap_or(0)));
                }
                if is_move && batch.get(i + 1).is_some_and(|Out::To(d2, v2)| d2 == dev && v2["t"] == "m") {
                    continue;
                }
                send(dev, v.clone());
            }
        }
    }

    /* ── 받는 쪽 (노트북): 중심 PC 가 보낸 입력을 넣는다 ── */

    static HELD: Mutex<(Vec<u32>, u8)> = Mutex::new((Vec::new(), 0));

    fn send_inputs(v: &[INPUT]) {
        unsafe {
            SendInput(v, std::mem::size_of::<INPUT>() as i32);
        }
    }

    fn mouse_in(flags: MOUSE_EVENT_FLAGS, dx: i32, dy: i32, data: i32) -> INPUT {
        INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx, dy, mouseData: data as u32, dwFlags: flags, ..Default::default() } } }
    }

    fn move_to(x: f64, y: f64) {
        // 가상 데스크톱 기준 0..65535 (물리 px — DPI 인식 프로세스)
        let (vx, vy, vw, vh) = unsafe { (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN), GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1), GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1)) };
        let nx = ((x - vx as f64 + 0.5) * 65536.0 / vw as f64) as i32;
        let ny = ((y - vy as f64 + 0.5) * 65536.0 / vh as f64) as i32;
        send_inputs(&[mouse_in(MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK, nx, ny, 0)]);
    }

    fn button(b: u8, d: bool) {
        let (f, data) = match (b, d) {
            (1, true) => (MOUSEEVENTF_LEFTDOWN, 0),
            (1, false) => (MOUSEEVENTF_LEFTUP, 0),
            (2, true) => (MOUSEEVENTF_RIGHTDOWN, 0),
            (2, false) => (MOUSEEVENTF_RIGHTUP, 0),
            (3, true) => (MOUSEEVENTF_MIDDLEDOWN, 0),
            (3, false) => (MOUSEEVENTF_MIDDLEUP, 0),
            (4 | 5, true) => (MOUSEEVENTF_XDOWN, if b == 4 { XBUTTON1 } else { XBUTTON2 } as i32),
            (4 | 5, false) => (MOUSEEVENTF_XUP, if b == 4 { XBUTTON1 } else { XBUTTON2 } as i32),
            _ => return,
        };
        send_inputs(&[mouse_in(f, 0, 0, data)]);
    }

    fn key(sc: u32, vk: u32, d: bool) {
        let up = if d { KEYBD_EVENT_FLAGS(0) } else { KEYEVENTF_KEYUP };
        // 한/영 · 한자: 가상 키 + 원래 스캔 (super::ime_key — 스캔코드만으로는 키보드 종류마다 다르고, 가상 키만으로는 WebView2 가 무시)
        let ki = if let Some((v, s, ext)) = super::ime_key(sc, vk) {
            if d {
                crate::log_to("input.log", &format!("받음 vk {vk:#x} sc {sc:#x} → 넣음 vk {v:#x} scan {s:#x}{}", if ext { " 확장" } else { "" }));
            }
            let ext = if ext { KEYEVENTF_EXTENDEDKEY } else { KEYBD_EVENT_FLAGS(0) };
            KEYBDINPUT { wVk: VIRTUAL_KEY(v), wScan: s, dwFlags: ext | up, ..Default::default() }
        } else {
            let ext = if sc & 0xE000 != 0 { KEYEVENTF_EXTENDEDKEY } else { KEYBD_EVENT_FLAGS(0) };
            KEYBDINPUT { wScan: (sc & 0xFF) as u16, dwFlags: KEYEVENTF_SCANCODE | ext | up, ..Default::default() }
        };
        send_inputs(&[INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } }]);
    }

    /// 폰(mobile.rs): 글자를 그대로 친다 — KEYEVENTF_UNICODE 라 한글·이모지도 자판 배치와 상관없이. 줄바꿈은 Enter
    pub fn text(s: &str) {
        let mut v = Vec::new();
        for u in s.replace("\r\n", "\n").encode_utf16() {
            if u == u16::from(b'\n') {
                v.extend(vk_pair(VK_RETURN.0));
                continue;
            }
            for up in [KEYBD_EVENT_FLAGS(0), KEYEVENTF_KEYUP] {
                v.push(INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wScan: u, dwFlags: KEYEVENTF_UNICODE | up, ..Default::default() } } });
            }
        }
        for c in v.chunks(64) {
            send_inputs(c);
        }
    }

    /// 폰(mobile.rs): 가상 키 하나 누르고 떼기 (Enter · ⌫ · 화살표 …)
    pub fn tap(vk: u16) {
        send_inputs(&vk_pair(vk));
    }

    fn vk_pair(vk: u16) -> [INPUT; 2] {
        // 화살표 · Home/End · Delete 는 확장 키 (아니면 숫자 키패드로 읽힌다)
        let ext = if matches!(vk, 0x21..=0x28 | 0x2D | 0x2E) { KEYEVENTF_EXTENDEDKEY } else { KEYBD_EVENT_FLAGS(0) };
        [KEYBD_EVENT_FLAGS(0), KEYEVENTF_KEYUP].map(|up| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), dwFlags: ext | up, ..Default::default() } } })
    }

    /// 중심 PC 에서 온 입력 메시지 하나
    pub fn inject(m: &Value) {
        let num = |k: &str| m[k].as_f64().unwrap_or(0.0);
        match m["t"].as_str().unwrap_or("") {
            "enter" | "m" => move_to(num("x"), num("y")),
            "b" => {
                let (b, d) = (num("b") as u8, m["d"] == true);
                let mut h = HELD.lock().unwrap();
                if d { h.1 |= 1 << b } else { h.1 &= !(1 << b) }
                drop(h);
                button(b, d);
            }
            "w" => {
                let (dx, dy) = (num("dx") as i32, num("dy") as i32);
                if dy != 0 {
                    send_inputs(&[mouse_in(MOUSEEVENTF_WHEEL, 0, 0, dy)]);
                }
                if dx != 0 {
                    send_inputs(&[mouse_in(MOUSEEVENTF_HWHEEL, 0, 0, dx)]);
                }
            }
            "k" => {
                let (sc, vk, d) = (num("sc") as u32, num("vk") as u32, m["d"] == true);
                let mut h = HELD.lock().unwrap();
                let id = sc | vk << 16;
                h.0.retain(|x| *x != id);
                if d {
                    h.0.push(id);
                }
                drop(h);
                key(sc, vk, d);
            }
            // 떠남: 눌린 채 남은 키 · 버튼을 모두 뗀다
            "leave" => {
                let (keys, btns) = std::mem::take(&mut *HELD.lock().unwrap());
                for k in keys {
                    key(k & 0xFFFF, k >> 16, false);
                }
                for b in 1..=5u8 {
                    if btns & (1 << b) != 0 {
                        button(b, false);
                    }
                }
            }
            _ => {}
        }
    }

    /// 지금 커서 자리 (받는 쪽 물결)
    pub fn cursor() -> (i32, i32) {
        let mut p = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut p);
        }
        (p.x, p.y)
    }

    /* ── 클립보드 (텍스트) ── */
    use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData};
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    const CF_UNICODETEXT: u32 = 13;

    /// 0.2.8: 이 프로세스 안 클립보드는 한 번에 한 스레드만. 넘어감 스레드(clip_get — 넘어갈 때마다 새 스레드)와
    /// 받는 스레드(clip_set — 상대가 떠나며 보낸 글)가 겹치면: 소유 창 없이(NULL) 연 클립보드는 같은 프로세스의 다른 스레드도
    /// 열 수 있어, 한쪽 EmptyClipboard 가 우리가 넣었던(우리 힙의) 글 메모리를 풀고 다른 쪽이 그걸 GlobalLock·GlobalUnlock 한다
    /// → 힙 손상 후보(0.2.5 0xc0000374 · 0.2.6 Arc 깨짐, 둘 다 넘어감 무렵). 소유 창도 입력 스레드 창으로(NULL 소유면 SetClipboardData 가 실패할 수 있다).
    static CLIP_LOCK: Mutex<()> = Mutex::new(());

    fn open() -> Option<std::sync::MutexGuard<'static, ()>> {
        let g = CLIP_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let owner = HOST.load(Ordering::Relaxed);
        // 다른 앱이 잠깐 열고 있을 수 있다 → 몇 번 다시
        (0..5)
            .any(|i| {
                if i > 0 {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                unsafe { OpenClipboard((owner != 0).then(|| HWND(owner as _))).is_ok() }
            })
            .then_some(g)
    }

    pub fn clip_get() -> Option<String> {
        let _g = open()?;
        let s = unsafe {
            GetClipboardData(CF_UNICODETEXT).ok().and_then(|h| {
                let hg = windows::Win32::Foundation::HGLOBAL(h.0);
                let p = GlobalLock(hg) as *const u16;
                if p.is_null() {
                    return None;
                }
                let cap = (windows::Win32::System::Memory::GlobalSize(hg) / 2).min(1 << 20);
                let mut n = 0;
                while n < cap && *p.add(n) != 0 {
                    n += 1;
                }
                let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
                let _ = GlobalUnlock(hg);
                Some(s)
            })
        };
        unsafe {
            let _ = CloseClipboard();
        }
        s
    }

    pub fn clip_set(text: &str) {
        let w: Vec<u16> = text.encode_utf16().chain([0]).collect();
        let Some(_g) = open() else { return };
        unsafe {
            let _ = EmptyClipboard();
            if let Ok(hg) = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2) {
                let p = GlobalLock(hg) as *mut u16;
                if !p.is_null() {
                    std::ptr::copy_nonoverlapping(w.as_ptr(), p, w.len());
                    let _ = GlobalUnlock(hg);
                    let _ = SetClipboardData(CF_UNICODETEXT, Some(windows::Win32::Foundation::HANDLE(hg.0)));
                }
            }
            let _ = CloseClipboard();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg(dev: &str, side: &str, win: (f64, f64), mac: (f64, f64)) -> Seg {
        Seg { dev: dev.into(), side: side.into(), win, mac, edge: [0.0; 4] }
    }

    /// 데스크톱 두 모니터(-1920..1920) 오른쪽 위 절반에 맥(1512x982 포인트), 왼쪽에 노트북(1920x1080)
    fn router() -> Router {
        Router {
            win: [-1920.0, 0.0, 1920.0, 1080.0],
            segs: vec![seg("mac", "right", (0.0, 50.0), (0.0, 100.0)), seg("lap", "left", (0.0, 100.0), (0.0, 100.0))],
            devs: vec![("mac".into(), [0.0, 0.0, 1512.0, 982.0]), ("lap".into(), [0.0, 0.0, 1920.0, 1080.0])],
            at: None,
            ..Default::default()
        }
    }

    #[test]
    fn crossing_right_lands_on_the_macs_left_edge() {
        let mut r = router();
        assert_eq!(r.local(1000.0, 270.0, 0), Act::Pass, "가장자리가 아니면 그대로");
        assert_eq!(r.local(1919.0, 700.0, 0), Act::Pass, "구간(위 절반) 밖이면 넘어가지 않는다");
        // 위 절반의 가운데 (25%) → 맥 왼쪽 끝 50%
        assert_eq!(r.local(1919.0, 270.0, 0), Act::Enter { dev: "mac".into(), x: 0.0, y: 491.0 });
        assert_eq!(r.remote(100.0, 10.0, 0), Act::Move { dev: "mac".into(), x: 100.0, y: 501.0 });
        assert_eq!(r.remote(0.0, 5000.0, 0), Act::Move { dev: "mac".into(), x: 100.0, y: 981.0 }, "맥 안에 가둔다");
        assert_eq!(r.remote(2000.0, 0.0, 0), Act::Move { dev: "mac".into(), x: 1511.0, y: 981.0 }, "돌아오는 쪽이 아닌 끝도 가둔다");
    }

    #[test]
    fn coming_back_lands_one_pixel_inside_the_same_spot() {
        let mut r = router();
        r.local(1919.0, 270.0, 0);
        // 맥 왼쪽 끝 50% 로 나감 → 이 PC 오른쪽 끝 25% 한 칸 안쪽
        match r.remote(-1.0, 0.0, 0) {
            Act::Leave { dev, x, y } => {
                assert_eq!(dev, "mac");
                assert_eq!(x, 1918.0);
                assert!((y - 270.0).abs() < 1.0, "y {y}");
            }
            a => panic!("{a:?}"),
        }
        assert!(r.at.is_none());
        assert_eq!(r.local(1918.0, 270.0, 0), Act::Pass, "한 칸 안쪽이라 바로 다시 넘어가지 않는다");
    }

    #[test]
    fn left_laptop_and_vertical_sides() {
        let mut r = router();
        assert_eq!(r.local(-1920.0, 540.0, 0), Act::Enter { dev: "lap".into(), x: 1919.0, y: 540.0 });
        assert!(matches!(r.remote(5.0, 0.0, 0), Act::Leave { ref dev, x, .. } if dev == "lap" && x == -1919.0));
        let mut r = Router { win: [0.0, 0.0, 1920.0, 1080.0], segs: vec![seg("m", "up", (0.0, 100.0), (0.0, 100.0))], devs: vec![("m".into(), [0.0, 0.0, 1000.0, 500.0])], at: None, ..Default::default() };
        assert_eq!(r.local(960.0, 0.0, 0), Act::Enter { dev: "m".into(), x: 500.0, y: 499.0 });
        assert!(matches!(r.remote(0.0, 1.0, 0), Act::Leave { y, .. } if y == 1.0));
    }

    #[test]
    fn a_device_that_left_sends_the_cursor_home() {
        let mut r = router();
        r.local(1919.0, 270.0, 0);
        r.devs.retain(|d| d.0 != "mac");
        assert!(matches!(r.remote(1.0, 0.0, 0), Act::Leave { .. }));
        assert!(r.at.is_none());
    }

    #[test]
    fn double_tap_crosses_only_on_a_quick_second_touch() {
        let mut r = Router { tap_ms: DOUBLE_TAP_MS, ..router() };
        assert_eq!(r.local(1919.0, 270.0, 1000), Act::Arm { side: "right".into(), x: 1919.0, y: 270.0 }, "처음 닿음 = 빛만");
        assert_eq!(r.local(1919.0, 271.0, 1100), Act::Pass, "닿은 채 밀어도 안 넘어감");
        assert_eq!(r.local(1900.0, 271.0, 1200), Act::Pass, "물러남");
        assert!(matches!(r.local(1919.0, 270.0, 1400), Act::Enter { .. }), "0.4초 안에 다시 닿음 = 넘어감");
        assert!(matches!(r.remote(-1.0, 0.0, 2000), Act::Move { .. }), "돌아올 때도 처음 닿음은 가둔다");
        assert!(matches!(r.remote(5.0, 0.0, 2100), Act::Move { .. }), "물러남");
        assert!(matches!(r.remote(-10.0, 0.0, 2200), Act::Leave { .. }), "다시 닿음 = 돌아옴");
        let mut r = Router { tap_ms: DOUBLE_TAP_MS, ..router() };
        r.local(1919.0, 270.0, 0);
        r.local(1900.0, 270.0, 100);
        assert!(matches!(r.local(1919.0, 270.0, 900), Act::Arm { .. }), "늦으면 처음부터(다시 빛)");
        let mut r = Router { tap_ms: DOUBLE_TAP_MS, ..router() };
        r.local(1919.0, 270.0, 0);
        r.local(1900.0, 270.0, 100);
        assert!(matches!(r.local(1919.0, 270.0, 450), Act::Arm { .. }), "0.45초 = 늦음 (간격 0.4초)");
        let mut r = router();
        assert!(matches!(r.local(1919.0, 270.0, 0), Act::Enter { .. }), "두 번 톡톡 끔 = 바로 넘어감");
    }

    #[test]
    fn ime_keys_carry_virtual_key_and_scan() {
        // 오른쪽 Alt 가 한/영인 키보드(kbd101a): 훅이 받은 그대로 sc E038 · vk 0x15 → 가상 키 + 스캔 0x38 확장
        assert_eq!(ime_key(0xE038, 0x15), Some((0x15, 0x38, true)));
        // 한자(오른쪽 Ctrl, E01D)
        assert_eq!(ime_key(0xE01D, 0x19), Some((0x19, 0x1D, true)));
        // 스캔 없이 온 한/영 · 한자 = 한/영 · 한자 키 자리
        assert_eq!(ime_key(0, 0x15), Some((0x15, 0x72, true)));
        assert_eq!(ime_key(0xE000, 0x19), Some((0x19, 0x71, true)));
        // 전용 한/영 키(확장 아님)는 그대로
        assert_eq!(ime_key(0x72, 0x15), Some((0x15, 0x72, false)));
        // 다른 키(오른쪽 Alt 가 VK_RMENU 인 키보드 포함)는 스캔코드로 — 받는 PC 배열대로
        assert_eq!(ime_key(0xE038, 0xA5), None);
        assert_eq!(ime_key(0x1E, 0x41), None);
        // 보내는 메시지는 훅 값 그대로
        assert_eq!(key_msg(0x38, true, 0x15, true), serde_json::json!({ "t": "k", "sc": 0xE038, "vk": 0x15, "d": true }));
    }

    #[test]
    fn key_messages_mark_extended_keys() {
        assert_eq!(key_msg(0x1D, true, 0xA3, true), serde_json::json!({ "t": "k", "sc": 0xE01D, "vk": 0xA3, "d": true }));
        assert_eq!(key_msg(0x1E, false, 0x41, false)["sc"], 0x1E);
    }
}
