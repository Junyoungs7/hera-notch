// 노치 트리거 · 상태 기계 · 기하 (순수 — 외부 크레이트 없음, OS 호출 없음).
// watch.rs 30Hz 루프가 표본을 넣고 열기/닫기를 받는다. 시안: OFA agent_talk/hera-float-mock-r4.html
// 시험(WSL, Windows 에서 cargo test 금지): rustc --edition 2021 --test src-tauri/src/notch.rs -o ~/scratch/notch-test && ~/scratch/notch-test

/// (장치 이름, [x, y, w, h] 물리 px, 배율, 주 모니터) — watch::monitors() 와 같은 모양
pub type Mon = (String, [f64; 4], f64, bool);

/// 창 논리 크기: 가장 큰 위 판(알림 줄 320 · 설정 330 높이) + 위 틈 8 + 그림자 여유
pub const WIN: (f64, f64) = (480.0, 400.0);
/// 옆 자리 창: 세로 판 72 + 이름 쪽지(판 옆) 160 + 틈 · 그림자, 높이 = 세로 판 408 + 여유
pub const WIN_SIDE: (f64, f64) = (280.0, 480.0);
/// 트리거: 끝 가운데 180 × 3 (논리 px) — 위는 가로, 옆은 세로
const ZONE: (f64, f64) = (180.0, 3.0);

/// 노치 자리 (store notch.place = "top" · "left" · "right")
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Place {
    #[default]
    Top,
    Left,
    Right,
}
impl Place {
    pub fn parse(s: &str) -> Self {
        match s {
            "left" => Place::Left,
            "right" => Place::Right,
            _ => Place::Top,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Place::Top => "top",
            Place::Left => "left",
            Place::Right => "right",
        }
    }
}
/// 판을 벗어난 뒤 닫히기까지
pub const LEAVE_MS: u64 = 400;
/// 머무는 시간 짧게 / 보통 / 길게
pub const DWELLS: [u64; 3] = [150, 250, 500];

/// 표본 하나 (30Hz)
#[derive(Clone, Copy, Debug, Default)]
pub struct Input {
    pub t: u64,
    /// 왼쪽 단추 눌림
    pub lb: bool,
    /// 앞 창을 옮기거나 크기 바꾸는 중
    pub moving: bool,
    /// 전체 화면 · 발표 · 게임
    pub full: bool,
    /// 커서가 열린 판 위
    pub on_panel: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ev {
    None,
    Open,
    Close,
}

/// 노치가 나올 모니터. choice = 모니터 이름 · "mouse"(커서 있는 모니터) · ""(주 모니터). 고른 모니터가 빠지면 주 모니터.
pub fn pick(mons: &[Mon], choice: &str, x: f64, y: f64) -> Option<usize> {
    let primary = || mons.iter().position(|m| m.3).or(if mons.is_empty() { None } else { Some(0) });
    match choice {
        "mouse" => mons.iter().position(|m| inside(&m.1, x, y)).or_else(primary),
        "" => primary(),
        name => mons.iter().position(|m| m.0 == name).or_else(primary),
    }
}

fn inside(r: &[f64; 4], x: f64, y: f64) -> bool {
    x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3]
}

/// 트리거 rect (물리 px): 그 끝 가운데 180 × 3, 배율만큼
pub fn zone(m: &Mon, p: Place) -> [f64; 4] {
    let (r, s) = (m.1, m.2);
    let (a, b) = (ZONE.0 * s, ZONE.1 * s);
    match p {
        Place::Top => [r[0] + r[2] / 2.0 - a / 2.0, r[1], a, b],
        Place::Left => [r[0], r[1] + r[3] / 2.0 - a / 2.0, b, a],
        Place::Right => [r[0] + r[2] - b, r[1] + r[3] / 2.0 - a / 2.0, b, a],
    }
}

pub fn in_zone(m: &Mon, p: Place, x: f64, y: f64) -> bool {
    inside(&zone(m, p), x, y)
}

/// 노치 창 rect (물리 px, 정수): 그 끝 가운데에 붙인 창 × 배율
pub fn win_rect(m: &Mon, p: Place) -> [i32; 4] {
    let (r, s) = (m.1, m.2);
    let base = if p == Place::Top { WIN } else { WIN_SIDE };
    let (w, h) = ((base.0 * s).round(), (base.1 * s).round());
    let (cx, cy) = ((r[0] + (r[2] - w) / 2.0).round(), (r[1] + (r[3] - h) / 2.0).round());
    let (x, y) = match p {
        Place::Top => (cx, r[1]),
        Place::Left => (r[0], cy),
        Place::Right => (r[0] + r[2] - w, cy),
    };
    [x as i32, y as i32, w as i32, h as i32]
}

/// 자리를 바꾼 뒤 떠나도 안 닫히는 시간 (ms)
pub const MOVE_GRACE_MS: u64 = 1500;

/// 머묾 → 열림 → 벗어나면 닫힘
#[derive(Default, Debug)]
pub struct Notch {
    pub open: bool,
    dwell_at: Option<u64>,
    leave_at: Option<u64>,
    /// 트리거 안에서 눌렀다 → 트리거 밖으로 나갔다 와야 다시 켜짐 (탭을 누르고 그대로 둔 손)
    disarmed: bool,
    /// 단축키 · 자리 바꿈으로 연 노치: 커서가 떠나도 안 닫힘 (Esc · 다른 창 누름 · 단축키로 닫음)
    pub pinned: bool,
}

impl Notch {
    /// z = 커서가 트리거 안인가, dwell = 머무는 시간(ms)
    pub fn tick(&mut self, i: &Input, z: bool, dwell: u64) -> Ev {
        if !z {
            self.disarmed = false;
        } else if i.lb {
            self.disarmed = true;
        }
        if self.open {
            if self.pinned {
                return Ev::None;
            }
            if z || i.on_panel {
                self.leave_at = None;
                return Ev::None;
            }
            let at = *self.leave_at.get_or_insert(i.t);
            if i.t.saturating_sub(at) >= LEAVE_MS {
                self.close();
                return Ev::Close;
            }
            return Ev::None;
        }
        if z && !(i.lb || i.moving || i.full || self.disarmed) {
            let at = *self.dwell_at.get_or_insert(i.t);
            if i.t.saturating_sub(at) >= dwell {
                self.open = true;
                self.dwell_at = None;
                self.leave_at = None;
                return Ev::Open;
            }
        } else {
            self.dwell_at = None;
        }
        Ev::None
    }

    /// 단축키로 바로 엶 (머묾 없음, 떠나도 안 닫힘)
    pub fn force_open(&mut self) {
        self.open = true;
        self.pinned = true;
        self.dwell_at = None;
        self.leave_at = None;
    }

    /// 자리를 바꿔 창이 옮겨감 — 커서는 옛 자리에 있으니 MOVE_GRACE_MS 동안은 떠나도 안 닫힘 (고정은 그대로)
    pub fn moved(&mut self, t: u64) {
        self.leave_at = Some(t + MOVE_GRACE_MS);
    }

    /// 알림 때문에 고정했던 것을 푼다 — 그 뒤는 평소대로(커서가 판에 없으면 0.6초 뒤 닫힘)
    pub fn unpin(&mut self) {
        self.pinned = false;
        self.leave_at = None;
    }

    /// 밖에서 닫음 (모니터가 빠짐 · Esc · 단축키 등)
    pub fn close(&mut self) {
        self.open = false;
        self.pinned = false;
        self.dwell_at = None;
        self.leave_at = None;
    }
}

/* ── 노치 알림 (W3) ── tray::toast · 허락(mobile_ai ask) · 짝 확인이 여기로. 보이는 건 늘 위 노치(옆 판이 열려 있으면 그 안).
   잠깐 알림(받기 8초 · 나머지 3초)은 하나씩, 보이기 시작한 때부터 잰다(전체 화면 중엔 쌓아 둠). 커서가 판 위면 다시 잼.
   묻는 알림(허락 · 짝 확인)은 답할 때까지 — JS 가 6초 뒤(또는 접힘) "허락 N" 으로 접는다. */
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Alert {
    pub seq: u64,
    /// recv · copy · conn · drop · sent · fail · ask · pair
    pub kind: String,
    pub title: String,
    pub sub: String,
    /// ask = 허락 id(code-…) · pair = "link" | "people" · recv = 받은 파일 경로
    pub key: String,
    pub danger: bool,
    pub at: u64,
    pub shown: Option<u64>,
    /// 닫았다 다시 뜬 묻는 알림 — 바로 접힌 채
    pub folded: bool,
}

impl Alert {
    pub fn sticky(&self) -> bool {
        matches!(self.kind.as_str(), "ask" | "pair")
    }
    pub fn ms(&self) -> u64 {
        match self.kind.as_str() {
            "recv" | "drop" => 8000, // 끊김은 놓치면 왜 안 넘어가는지 모른다
            "conn" => 5000,
            _ => 3000,
        }
    }
}

pub const ALERTS_MAX: usize = 20;

#[derive(Default, Debug)]
pub struct Alerts {
    pub list: Vec<Alert>,
    pub seq: u64,
}

impl Alerts {
    /// 넣기 — 같은 허락 id · 같은 짝 확인은 바꿔 끼움. 넘치면 오래된 잠깐 알림부터 뺌
    pub fn push(&mut self, mut a: Alert, now: u64) {
        self.seq += 1;
        a.seq = self.seq;
        a.at = now;
        a.shown = None;
        if a.sticky() {
            self.list.retain(|x| !(x.kind == a.kind && x.key == a.key));
        }
        self.list.push(a);
        while self.list.len() > ALERTS_MAX {
            let i = self.list.iter().position(|x| !x.sticky()).unwrap_or(0);
            self.list.remove(i);
        }
    }

    /// 그 종류 · 열쇠 알림을 뺌 (답함 · 다른 곳에서 답함 · ask-gone). 뺐으면 true
    pub fn drop_key(&mut self, kind: &str, key: &str) -> bool {
        let n = self.list.len();
        self.list.retain(|x| !(x.kind == kind && x.key == key));
        n != self.list.len()
    }

    pub fn take(&mut self, seq: u64) -> Option<Alert> {
        let i = self.list.iter().position(|x| x.seq == seq)?;
        Some(self.list.remove(i))
    }

    /// 그 종류 알림을 다 뺌 (허락 표가 비었음 · ARA 가 떠남 · 허락 알림 끔). 뺐으면 true
    pub fn drop_kind(&mut self, kind: &str) -> bool {
        let n = self.list.len();
        self.list.retain(|x| x.kind != kind);
        n != self.list.len()
    }

    /// 노치를 열어 보일 알림이 있음 — 사용자가 닫아 접힌 묻는 알림은 다시 열지 않음(새 건이 오면 다시)
    pub fn wants_open(&self) -> bool {
        self.list.iter().any(|a| !a.folded)
    }

    /// 노치를 닫음 — 잠깐 알림은 버리고 묻는 알림은 접힌 채 남김
    pub fn dismiss(&mut self) -> bool {
        let n = self.list.len();
        self.list.retain(|x| x.sticky());
        let mut ch = n != self.list.len();
        for a in self.list.iter_mut().filter(|a| !a.folded) {
            a.folded = true;
            ch = true;
        }
        ch
    }

    /// 매 틱: visible = 노치가 알림을 보이는 중(열림 · 전체 화면 아님), hover = 커서가 판 위. 바뀌었으면 true
    pub fn tick(&mut self, now: u64, visible: bool, hover: bool) -> bool {
        let Some(a) = self.list.iter_mut().find(|a| !a.sticky()) else { return false };
        if !visible {
            a.shown = None; // 가려졌다 다시 보이면 처음부터 잼(전체 화면에 끊긴 알림이 안 보이고 사라지지 않게)
            return false;
        }
        let at = *a.shown.get_or_insert(now);
        if hover {
            a.shown = Some(now);
            return false;
        }
        if now.saturating_sub(at) >= a.ms() {
            let seq = a.seq;
            self.list.retain(|x| x.seq != seq);
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn two() -> Vec<Mon> {
        // 1: 1920×1080 배율 1 (주) · 2: 오른쪽 2560×1440 배율 1.5
        vec![("DISPLAY1".into(), [0.0, 0.0, 1920.0, 1080.0], 1.0, true), ("DISPLAY2".into(), [1920.0, 0.0, 2560.0, 1440.0], 1.5, false)]
    }

    /// 30Hz 로 같은 자리에 ms 동안 — 처음 Open/Close 가 나온 시각
    fn run(n: &mut Notch, t0: u64, ms: u64, i: Input, z: bool, dwell: u64) -> Option<(u64, Ev)> {
        let mut t = t0;
        while t <= t0 + ms {
            let e = n.tick(&Input { t, ..i }, z, dwell);
            if e != Ev::None {
                return Some((t - t0, e));
            }
            t += 33;
        }
        None
    }

    const AT: Input = Input { t: 0, lb: false, moving: false, full: false, on_panel: false };

    #[test]
    fn dwell_opens_after_250_not_150() {
        let mut n = Notch::default();
        assert_eq!(run(&mut n, 0, 150, AT, true, 250), None, "0.15초엔 안 나옴");
        let mut n = Notch::default();
        let (ms, e) = run(&mut n, 0, 600, AT, true, 250).unwrap();
        assert_eq!(e, Ev::Open);
        assert!((250..300).contains(&ms), "{ms}");
        // 짧게 · 길게
        assert!(run(&mut Notch::default(), 0, 140, AT, true, 150).is_none());
        assert!(run(&mut Notch::default(), 0, 200, AT, true, 150).is_some());
        assert!(run(&mut Notch::default(), 0, 450, AT, true, 500).is_none());
    }

    #[test]
    fn blocked_by_press_drag_fullscreen() {
        for i in [Input { lb: true, ..AT }, Input { moving: true, ..AT }, Input { full: true, ..AT }] {
            assert_eq!(run(&mut Notch::default(), 0, 2000, i, true, 250), None, "{i:?}");
        }
        // 트리거 밖(탭 자리)엔 안 나옴
        assert_eq!(run(&mut Notch::default(), 0, 2000, AT, false, 250), None);
    }

    #[test]
    fn press_disarms_until_leaving_zone() {
        let mut n = Notch::default();
        // 머무는 중 누름 → 취소, 떼고 그대로 둬도 안 나옴
        assert_eq!(run(&mut n, 0, 100, AT, true, 250), None);
        n.tick(&Input { t: 133, lb: true, ..AT }, true, 250);
        assert_eq!(run(&mut n, 166, 2000, AT, true, 250), None);
        // 밖으로 나갔다 오면 다시 켜짐
        n.tick(&Input { t: 2200, ..AT }, false, 250);
        assert_eq!(run(&mut n, 2233, 600, AT, true, 250).map(|x| x.1), Some(Ev::Open));
    }

    #[test]
    fn leaving_closes_after_400ms_return_keeps() {
        let mut n = Notch::default();
        run(&mut n, 0, 600, AT, true, 250).unwrap();
        // 판 위 = 그대로
        assert_eq!(run(&mut n, 1000, 3000, Input { on_panel: true, ..AT }, false, 250), None);
        // 벗어남 0.3초 → 돌아옴 → 그대로
        assert_eq!(run(&mut n, 5000, 300, AT, false, 250), None);
        assert_eq!(run(&mut n, 5400, 1000, Input { on_panel: true, ..AT }, false, 250), None);
        // 벗어남 → 0.4초 뒤 닫힘
        let (ms, e) = run(&mut n, 7000, 1000, AT, false, 250).unwrap();
        assert_eq!(e, Ev::Close);
        assert!((400..450).contains(&ms), "{ms}");
        assert!(!n.open);
    }

    #[test]
    fn monitor_choice() {
        let m = two();
        assert_eq!(pick(&m, "", 3000.0, 10.0), Some(0)); // 주 모니터
        assert_eq!(pick(&m, "DISPLAY2", 10.0, 10.0), Some(1));
        assert_eq!(pick(&m, "DISPLAY9", 3000.0, 10.0), Some(0), "빠진 모니터 → 주 모니터");
        assert_eq!(pick(&m, "mouse", 3000.0, 10.0), Some(1));
        assert_eq!(pick(&m, "mouse", 10.0, 10.0), Some(0));
        assert_eq!(pick(&[], "mouse", 0.0, 0.0), None);
        // 다시 꽂히면 원래대로 (이름으로 고르므로)
        assert_eq!(pick(&m[..1], "DISPLAY2", 10.0, 10.0), Some(0));
        assert_eq!(pick(&m, "DISPLAY2", 10.0, 10.0), Some(1));
    }

    #[test]
    fn zone_and_window_scale_with_monitor() {
        let m = two();
        let t = Place::Top;
        assert_eq!(zone(&m[0], t), [870.0, 0.0, 180.0, 3.0]);
        assert_eq!(zone(&m[1], t), [1920.0 + 1280.0 - 135.0, 0.0, 270.0, 4.5]);
        // 모니터 2 에 고르면 모니터 1 위 가운데는 트리거가 아님 (호출자가 고른 모니터만 본다)
        assert!(in_zone(&m[0], t, 960.0, 0.0) && !in_zone(&m[1], t, 960.0, 0.0));
        assert!(!in_zone(&m[0], t, 860.0, 0.0) && !in_zone(&m[0], t, 960.0, 3.0), "탭 자리 · 트리거 아래");
        // 같은 논리 크기: 배율 1 은 480×400, 1.5 는 720×600
        assert_eq!(win_rect(&m[0], t), [720, 0, 480, 400]);
        assert_eq!(win_rect(&m[1], t), [1920 + 920, 0, 720, 600]);
    }

    #[test]
    fn side_places() {
        let m = two();
        let (l, r) = (Place::Left, Place::Right);
        // 왼 끝 가운데 3 × 180, 오른 끝은 마지막 3px
        assert_eq!(zone(&m[0], l), [0.0, 450.0, 3.0, 180.0]);
        assert_eq!(zone(&m[0], r), [1917.0, 450.0, 3.0, 180.0]);
        assert!(in_zone(&m[0], l, 0.0, 540.0) && !in_zone(&m[0], l, 3.0, 540.0) && !in_zone(&m[0], l, 0.0, 400.0));
        assert!(in_zone(&m[0], r, 1919.0, 540.0) && !in_zone(&m[0], r, 1916.0, 540.0));
        assert!(!in_zone(&m[0], l, 960.0, 0.0), "옆 자리면 위 가운데는 트리거 아님");
        // 창: 그 끝에 붙고 세로 가운데, 배율만큼
        assert_eq!(win_rect(&m[0], l), [0, 300, 280, 480]);
        assert_eq!(win_rect(&m[0], r), [1640, 300, 280, 480]);
        assert_eq!(win_rect(&m[1], r), [1920 + 2560 - 420, 360, 420, 720]);
        assert_eq!(zone(&m[1], l), [1920.0, 720.0 - 135.0, 4.5, 270.0]);
        assert_eq!((Place::parse("left"), Place::parse("x"), Place::Right.name()), (l, Place::Top, "right"));
    }

    #[test]
    fn hotkey_open_stays_until_closed() {
        let mut n = Notch::default();
        n.force_open();
        // 커서가 멀리 있어도 안 닫힘
        assert_eq!(run(&mut n, 0, 3000, AT, false, 250), None);
        assert!(n.open);
        n.close();
        assert!(!n.open && !n.pinned);
        // 닫은 뒤엔 다시 평소대로 (머묾으로 열리고 떠나면 닫힘)
        run(&mut n, 4000, 600, AT, true, 250).unwrap();
        assert_eq!(run(&mut n, 5000, 1000, AT, false, 250).map(|x| x.1), Some(Ev::Close));
    }

    fn al(kind: &str, key: &str) -> Alert {
        Alert { kind: kind.into(), title: "t".into(), key: key.into(), ..Default::default() }
    }

    #[test]
    fn alerts_one_at_a_time_from_when_shown() {
        let mut a = Alerts::default();
        a.push(al("copy", ""), 0);
        a.push(al("recv", "/f"), 0);
        // 전체 화면 중(안 보임): 아무리 지나도 그대로
        assert!(!a.tick(10_000, false, false));
        assert_eq!(a.list.len(), 2);
        // 보이기 시작 → 복사 3초 뒤 빠지고, 그다음 받기가 그때부터 8초
        assert!(!a.tick(20_000, true, false));
        assert!(a.tick(23_000, true, false));
        assert_eq!(a.list[0].kind, "recv");
        assert!(!a.tick(23_100, true, false));
        assert!(!a.tick(31_000, true, false), "받기는 8초");
        // 커서가 판 위면 다시 잼
        assert!(!a.tick(31_050, true, true));
        assert!(!a.tick(39_000, true, false));
        assert!(a.tick(39_100, true, false));
        assert!(a.list.is_empty());
    }

    #[test]
    fn dismissed_asks_dont_reopen_and_hidden_time_restarts() {
        let mut q = Alerts::default();
        let al = |kind: &str, key: &str| Alert { seq: 0, kind: kind.into(), title: "t".into(), sub: String::new(), key: key.into(), danger: false, at: 0, shown: None, folded: false };
        q.push(al("ask", "a"), 0);
        assert!(q.wants_open());
        q.dismiss();
        assert!(!q.wants_open() && q.list.len() == 1, "닫은 허락은 접힌 채 남고 다시 열지 않음");
        q.push(al("ask", "b"), 10);
        assert!(q.wants_open(), "새 허락은 다시 엶");
        assert!(q.drop_kind("ask") && q.list.is_empty());
        // 잠깐 알림: 2초 보이다 가려짐 → 다시 보이면 3초를 처음부터
        q.push(al("copy", ""), 0);
        q.tick(0, true, false);
        q.tick(2000, true, false);
        q.tick(2500, false, false);
        assert!(!q.tick(4000, true, false) && !q.tick(6900, true, false), "가려진 동안의 시간은 안 셈");
        assert!(q.tick(7000, true, false));
    }

    #[test]
    fn asks_stay_until_answered_and_replace_same_id() {
        let mut a = Alerts::default();
        a.push(al("ask", "code-1"), 0);
        a.push(al("ask", "code-1"), 5);
        a.push(al("pair", "link"), 6);
        assert_eq!(a.list.len(), 2, "같은 허락 id 는 바꿔 끼움");
        assert!(!a.tick(100_000, true, false), "묻는 알림은 시간으로 안 빠짐");
        a.push(al("copy", ""), 7);
        assert!(a.dismiss());
        assert_eq!(a.list.len(), 2, "닫으면 잠깐 알림만 버림");
        assert!(a.list.iter().all(|x| x.folded));
        assert!(a.drop_key("ask", "code-1"));
        assert!(!a.drop_key("ask", "code-1"));
        let seq = a.list[0].seq;
        assert_eq!(a.take(seq).map(|x| x.kind), Some("pair".into()));
        assert!(a.list.is_empty());
        for i in 0..30 {
            a.push(al("copy", ""), i);
        }
        assert_eq!(a.list.len(), ALERTS_MAX);
    }

    #[test]
    fn unpin_returns_to_normal_leave() {
        let mut n = Notch::default();
        n.force_open();
        assert_eq!(run(&mut n, 0, 2000, AT, false, 250), None);
        n.unpin();
        assert_eq!(run(&mut n, 3000, 1000, AT, false, 250).map(|x| x.1), Some(Ev::Close));
    }

    #[test]
    fn place_change_keeps_hover_open_briefly_then_closes() {
        let mut n = Notch::default();
        run(&mut n, 0, 600, AT, true, 250).unwrap();
        n.moved(1000);
        assert!(!n.pinned, "자리 바꿈은 고정하지 않음");
        // 커서는 옛 자리(판 밖) — 1.5초 동안은 그대로
        assert_eq!(run(&mut n, 1000, 1400, AT, false, 250), None);
        // 그 뒤 0.6초 지나면 닫힘
        assert_eq!(run(&mut n, 2400, 1500, AT, false, 250).map(|x| x.1), Some(Ev::Close));
    }
}
