// Hera Link: 이어진 기기(맥 · 다른 윈도우 PC)와의 연결 — 파일 채널(link_files) 하나로 입력 · 클립보드 · 파일 · 톡을 모두 나른다.
// 입력 엔진은 Hera 자체(input.rs): 중심 PC(role main)가 마우스·키보드를 잡아 넘기고, 받는 쪽(sub · 맥)은 넣기만 한다. Deskflow 는 쓰지 않는다.
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager};
use crate::HeraStore;

/// store `link.cfg` (link.enabled 는 따로)
#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct Cfg {
    pub me: String,
    pub side: String, // left / right / top / bottom — 첫 기기의 기본 위치 (설정 캔버스에서 옮긴다)
    pub file_port: u16,
    /// 맥 키 매핑 (맥 Hera 가 처리 — keymap 메시지로 보낸다): habit(윈도우 습관) / position / shortcuts / custom
    pub keymap: String,
    /// custom: (윈도우 수식키, 맥 수식키)
    pub key_rows: Vec<(String, String)>,
    /// 한/영: hera(맥 Hera 가 입력 소스 전환)
    pub ime: String,
    /// 이 PC 의 역할: main = 이 PC 마우스·키보드로 다른 기기를 움직임 · sub = 다른 PC(중심)가 이 PC 를 움직임
    pub role: String,
    /// sub: 중심 PC 주소 (비우면 같은 네트워크에서 자동으로 찾음)
    pub server: String,
    /// 0.2.6 의 두 번 툭 고르기("tap"). 1.0.4 부터 읽지 않는다 — 설정 스위치 store `link.tap`(기본 켬)으로 옮김.
    /// 옛 deskflow 때 남은 doubleTap 값도 쓰지 않는다(개발 PC에 true 로 남아 있어 기본이 바뀐다).
    pub cross: String,
}

/// 이 컴퓨터 이름 = 상대 화면에 보이는 이름. 맥은 시스템 설정 › 일반 › 공유의 컴퓨터 이름
fn pc_name() -> String {
    static N: OnceLock<String> = OnceLock::new(); // 설정을 읽을 때마다 불린다
    N.get_or_init(|| {
        #[cfg(target_os = "macos")]
        let n = std::process::Command::new("/usr/sbin/scutil").args(["--get", "ComputerName"]).output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
        #[cfg(not(target_os = "macos"))]
        let n = std::env::var("COMPUTERNAME").ok();
        n.filter(|n| !n.is_empty()).unwrap_or_else(|| if cfg!(target_os = "macos") { "Mac" } else { "Windows" }.into())
    })
    .clone()
}

impl Default for Cfg {
    fn default() -> Self {
        Cfg {
            me: pc_name(),
            side: "right".into(),
            file_port: 24810,
            keymap: "habit".into(),
            key_rows: vec![],
            ime: "hera".into(),
            role: "main".into(),
            server: String::new(),
            cross: String::new(),
        }
    }
}

/* ── 실행 (Windows) ── */

#[derive(Clone, Serialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub state: String, // off / waiting / connected
    pub detail: String,
    pub peer: String,
    pub on_peer: bool, // 커서가 맥 화면에 있음
    pub fingerprint: String, // 신뢰 대기 중인 맥 지문
}

static STATUS: Mutex<Status> = Mutex::new(Status { state: String::new(), detail: String::new(), peer: String::new(), on_peer: false, fingerprint: String::new() });

pub fn status() -> Status {
    let s = STATUS.lock().unwrap().clone();
    if s.state.is_empty() { Status { state: "off".into(), ..s } } else { s }
}

fn set(app: &AppHandle, f: impl FnOnce(&mut Status)) {
    let s = {
        let mut st = STATUS.lock().unwrap();
        f(&mut st);
        st.clone()
    };
    crate::tray::set_connected(app, s.state == "connected");
    let _ = app.emit("link-status", s);
}

pub fn read_cfg(app: &AppHandle) -> (bool, Cfg) {
    let Ok(s) = app.store("hera.json") else { return (false, Cfg::default()) };
    let on = s.get("link.enabled").and_then(|v| v.as_bool()).unwrap_or(false);
    let mut c: Cfg = s.get("link.cfg").and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
    // 빈 이름 = 이 PC 이름
    if c.me.trim().is_empty() {
        c.me = Cfg::default().me;
    }
    (on, c)
}

static APP: OnceLock<AppHandle> = OnceLock::new();

/// 설정이 바뀌었을 때 (패널 · 짝 맞춤 · 모니터) — 상태 줄 · 가장자리 · 입력 배치를 다시
pub fn apply() {
    if let Some(a) = APP.get() {
        refresh(a);
    }
}

/// 상태 줄: 꺼짐 / 기다림 / 연결됨 (+ 입력을 받을 수 없는 옛 맥 Hera 안내)
fn refresh(app: &AppHandle) {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let (on, c) = read_cfg(app);
    // 역할을 바꾸면 이어진 연결을 닫는다 — 메인으로 받아 둔 연결이 서브가 된 뒤에도 남아 서로 엇갈렸다(0.2.1).
    static LAST_ROLE: Mutex<Option<String>> = Mutex::new(None);
    let changed = LAST_ROLE.lock().unwrap().replace(c.role.clone()).is_some_and(|r| r != c.role);
    if changed {
        for x in CONNS.lock().unwrap().drain(..) {
            x.close();
        }
        if let Some(p) = PAIRING.lock().unwrap().take() {
            p.close();
        }
        #[cfg(windows)]
        crate::input::inject(&json!({ "t": "leave" }));
    }
    if on {
        files_start(app);
    } else {
        // 끄면 정말 끊는다 (받는 쪽은 눌린 키를 떼고 더 이상 입력을 받지 않는다)
        for x in CONNS.lock().unwrap().drain(..) {
            x.close();
        }
        if let Some(p) = PAIRING.lock().unwrap().take() {
            p.close();
        }
        #[cfg(windows)]
        crate::input::inject(&json!({ "t": "leave" }));
    }
    let conns = ready();
    live_notice(app, on, &conns);
    set(app, |s| {
        if !on {
            *s = Status { state: "off".into(), ..Default::default() };
        } else if conns.is_empty() {
            s.state = "waiting".into();
            s.on_peer = false;
            // 둘 다 메인이면 서로 기다리기만 한다 → 이유 한 줄(주변 비콘으로 안다)
            let mine = if c.role == "sub" { "sub" } else { "main" };
            let same: Vec<String> = crate::link_near::list().into_iter().filter(|n| n.role == mine).map(|n| n.name).collect();
            s.detail = match (mine, same.is_empty()) {
                ("main", false) => format!("{}도 메인이에요 — 한 대를 서브로 켜 주세요", same.join(", ")),
                ("sub", _) => Some(LINK_ERR.lock().unwrap().clone()).filter(|e| !e.is_empty()).unwrap_or_else(|| "메인 PC를 기다리는 중이에요 — 주변 목록에서 고르거나 메인 PC에서 [연결]을 눌러 주세요".into()),
                _ => String::new(),
            };
        } else {
            s.state = "connected".into();
            s.peer = conns.iter().map(|x| who(app, &x.peer_pk).0).collect::<Vec<_>>().join(" · ");
            s.detail = match conns.iter().find(|x| !x.input) {
                Some(old) => format!("{}의 Hera를 새 판으로 업데이트해야 마우스가 넘어가요", who(app, &old.peer_pk).0),
                None => String::new(),
            };
        }
    });
    update_edges(app);
}

/// 이어짐 · 끊김을 기기마다 노치에 알린다 (한 대가 남아 있어도 · 앞 소식이 남아 있으면 바꿔 끼움)
fn live_notice(app: &AppHandle, on: bool, conns: &[Arc<Conn>]) {
    static LIVE: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());
    let now: Vec<(String, String)> = conns.iter().map(|x| (x.peer_pk.clone(), who(app, &x.peer_pk).0)).collect();
    let was = std::mem::replace(&mut *LIVE.lock().unwrap(), now.clone());
    for (pk, name) in now.iter().filter(|n| !was.iter().any(|w| w.0 == n.0)) {
        crate::watch::notch_alert_drop("drop", pk);
        crate::tray::toast_with(app, "conn", &format!("{name} 연결됨"), "", pk);
    }
    for (pk, name) in was.iter().filter(|w| !now.iter().any(|n| n.0 == w.0)) {
        crate::watch::notch_alert_drop("conn", pk);
        // 직접 끈 것이 아니면 이유와 다음을 알려 준다
        let sub = if on && !held(app).contains(pk) { "절전이거나 네트워크가 끊겼어요 · 켜지면 다시 이어져요" } else { "" };
        crate::tray::toast_with(app, "drop", &format!("{name} 연결 끊김"), sub, pk);
    }
}

/* ── 모니터별 배치 (link_layout) ── */
use crate::link_layout::{self as ll, Mon};

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct MacMon {
    pub id: String,
    pub rect: [f64; 4],
}

/// store `link.layout` = { at: { 모니터 id: [x, y] (캔버스) } }
#[derive(Deserialize, Default)]
struct LayoutStore {
    #[serde(default)]
    at: std::collections::HashMap<String, [f64; 2]>,
}

/// 이어진 기기 (맥 · 다른 윈도우 노트북 …). store `link.devices`.
/// id = 파일 채널 공개키 hex (짝을 맞추기 전 맥 자리 표시는 "mac"), name = 엔진 화면 이름, os = "mac" | "win", mons = 그 기기가 보고한 모니터
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Dev {
    pub id: String,
    pub name: String,
    pub os: String,
    #[serde(default)]
    pub mons: Vec<MacMon>,
}

/// 기기 목록. 없으면 예전 한 대(맥) 설정에서 만든다 (link.peerPk · link.macMonitors · 맥 이름)
pub fn devices(app: &AppHandle) -> Vec<Dev> {
    let Ok(s) = app.store("hera.json") else { return vec![] };
    if let Some(v) = s.get("link.devices").and_then(|v| serde_json::from_value::<Vec<Dev>>(v).ok()) {
        return v;
    }
    // 0.2.4: 짝 맞춘 맥이 없으면 빈 목록 — 전엔 "mac" 자리 표시를 만들어 짝 맺은 적 없는 PC에도 맥북 줄이 떴다(빼도 다시 생김)
    let Some(id) = s.get("link.peerPk").and_then(|v| v.as_str().map(String::from)) else { return vec![] };
    let mons = s.get("link.macMonitors").and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
    let name = s.get("link.peerName").and_then(|v| v.as_str().map(String::from)).unwrap_or_else(|| "Mac".into());
    vec![Dev { id, name, os: "mac".into(), mons }]
}

pub fn save_devices(app: &AppHandle, devs: &[Dev]) {
    if let Ok(s) = app.store("hera.json") {
        s.set("link.devices", serde_json::to_value(devs).unwrap_or(Value::Null));
        let _ = s.save(); // 0.2.6: 곧장 — 자동 저장(100ms 미루기)은 쓰기가 잇따르면 계속 밀려, 엔진을 끄면 빼기가 되살아날 수 있었다
    }
    let _ = app.emit("link-devices", ());
}

/// 모니터를 아직 모를 때의 자리 표시 (맥 2대 · 노트북 1대 — 설정 캔버스에서 위치만 맞추면 된다)
pub fn placeholder(os: &str) -> Vec<MacMon> {
    if os == "mac" {
        vec![MacMon { id: "Mac 1".into(), rect: [0.0, 0.0, 1512.0, 982.0] }, MacMon { id: "Mac 2".into(), rect: [1512.0, 0.0, 1920.0, 1080.0] }]
    } else {
        vec![MacMon { id: "1".into(), rect: [0.0, 0.0, 1920.0, 1080.0] }]
    }
}

/// 캔버스 모니터 id: 맥은 예전 그대로(저장된 위치 유지), 윈도우 기기는 "<이름>:<모니터>"
pub fn mon_id(d: &Dev, m: &str) -> String {
    if d.os == "mac" {
        m.to_string()
    } else {
        format!("{}:{m}", d.name)
    }
}

/// 캔버스 위 모든 모니터. PC 모니터는 Windows 배치 그대로(주 모니터 배율로 나눔 — 맞닿음 유지),
/// 기기 모니터는 저장 위치 또는 기본(첫 기기 = 설정한 방향, 그다음 오른쪽 · 왼쪽 · 위 · 아래 중 남은 쪽)
pub fn layout(app: &AppHandle) -> Vec<Mon> {
    let wins = crate::watch::monitors();
    let s = wins.iter().find(|m| m.3).or(wins.first()).map_or(1.0, |m| m.2).max(0.5);
    let mut mons: Vec<Mon> = wins.iter().map(|(id, r, _, _)| Mon { id: id.clone(), mac: false, dev: String::new(), rect: *r, at: [r[0] / s, r[1] / s, r[2] / s, r[3] / s] }).collect();
    let store: LayoutStore = app.store("hera.json").ok().and_then(|st| st.get("link.layout")).and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
    let (wl, wt, wr, wb) = mons.iter().fold((f64::MAX, f64::MAX, f64::MIN, f64::MIN), |a, m| (a.0.min(m.at[0]), a.1.min(m.at[1]), a.2.max(m.at[0] + m.at[2]), a.3.max(m.at[1] + m.at[3])));
    let first = read_cfg(app).1.side;
    let order: Vec<&str> = std::iter::once(first.as_str()).chain(["right", "left", "top", "bottom"].into_iter().filter(|x| *x != first)).collect();
    for (i, d) in devices(app).iter().enumerate() {
        let ms = if d.mons.is_empty() { placeholder(&d.os) } else { d.mons.clone() };
        let (ml, mt) = ms.iter().fold((f64::MAX, f64::MAX), |a, m| (a.0.min(m.rect[0]), a.1.min(m.rect[1])));
        let (mw, mh) = ms.iter().fold((0.0f64, 0.0f64), |a, m| (a.0.max(m.rect[0] + m.rect[2] - ml), a.1.max(m.rect[1] + m.rect[3] - mt)));
        // 기본 위치: 기기 배치를 통째로 PC 경계 상자의 그 방향에 붙임 (다섯째부터는 오른쪽에 이어서)
        let (ox, oy) = match order.get(i).copied().unwrap_or("right") {
            "left" => (wl - mw, wt),
            "top" => (wl, wt - mh),
            "bottom" => (wl, wb),
            _ => (wr + if i >= 4 { (i - 3) as f64 * 2000.0 } else { 0.0 }, wt),
        };
        for m in ms {
            let id = mon_id(d, &m.id);
            let def = [ox + m.rect[0] - ml, oy + m.rect[1] - mt];
            let [x, y] = store.at.get(&id).copied().unwrap_or(def);
            mons.push(Mon { id, mac: true, dev: d.id.clone(), rect: m.rect, at: [x, y, m.rect[2], m.rect[3]] });
        }
    }
    mons
}

pub fn plan(app: &AppHandle) -> (Vec<Mon>, ll::Plan) {
    let mons = layout(app);
    let p = ll::plan(&mons);
    (mons, p)
}

/// 짝을 맞춘 윈도우 PC 는 '사람'으로도 등록 (같은 키 — 톡 · 빠른 톡 · 친한 친구 · 사람에게 보내기가 바로 된다)
fn register_person(app: &AppHandle, pk: &str, name: &str) {
    if let Ok(s) = app.store("hera.json") {
        let k = format!("people:{pk}");
        if !s.has(&k) {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
            s.set(k, json!({ "id": pk, "name": name, "at": now }));
        }
    }
}

/* ── 넘어감: 파란 물결(스위치 `ripple.enabled`) · crossed 알림 · 한/영 가로채기 ── */

/// 이 PC 경계 상자 [l, t, r, b] (물리 px)
fn desk_bbox() -> [f64; 4] {
    crate::watch::monitors().iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, (_, r, _, _)| [b[0].min(r[0]), b[1].min(r[1]), b[2].max(r[0] + r[2]), b[3].max(r[1] + r[3])])
}

static ONCE: Mutex<crate::crossing::Debounce> = Mutex::new(crate::crossing::Debounce(None));

/// 넘어감 물결 + 벽 일렁임 (한 넘어감에 한 번). on_peer = 맥으로 떠남, at = 들어온 자리(이 PC 좌표, 있으면)
#[cfg(windows)]
fn crossing_fx(app: &AppHandle, on_peer: bool, at: Option<(i32, i32)>) {
    use crate::crossing::{leave_point, wall_for, Side};
    if !crate::UI.load(std::sync::atomic::Ordering::Relaxed) || !crate::flag(app, "ripple.enabled", true) || !ONCE.lock().unwrap().accept(on_peer, crate::watch::now_ms()) {
        return;
    }
    let mons: Vec<([i32; 4], f64)> = crate::watch::monitors().iter().map(|(_, r, s, _)| ([r[0] as i32, r[1] as i32, r[2] as i32, r[3] as i32], *s)).collect();
    let b = desk_bbox();
    let bb = [b[0] as i32, b[1] as i32, b[2] as i32, b[3] as i32];
    // 방향: 들어온 자리가 있으면 그 자리, 떠날 때는 넘어가기 직전 커서가 닿아 있던 끝 (여러 기기라 설정 한 방향으로는 모른다)
    let side = match at {
        Some((x, y)) => Side::parse(ll::nearest_side(b, x as f64, y as f64)),
        None => crate::crossing::leave_side(&crate::watch::cursor_samples(), crate::watch::now_ms(), bb).or_else(|| Side::parse(&read_cfg(app).1.side)),
    }
    .unwrap_or(Side::Right);
    // 떠날 때는 '지금 커서'가 아니라 넘어가기 직전 표본 (입력 엔진이 커서를 가운데로 옮겨 숨긴다)
    // 들어올 때: 커서가 끝에서 한 칸 안쪽에 내려온다 → 물결은 그 방향 화면 끝에 붙인다
    let (x, y) = match at {
        Some(p) => crate::crossing::on_edge(side, p, bb),
        None => leave_point(side, &crate::watch::cursor_samples(), crate::watch::now_ms(), bb),
    };
    let kind = if on_peer { crate::ripple::Kind::Leave } else { crate::ripple::Kind::Enter };
    crate::ripple::show_crossing(x, y, side.name(), kind, wall_for(side, (x, y), &mons));
}

/// 한 기기에게
pub fn send_to(pk: &str, v: Value) {
    if let Some(c) = ready().into_iter().find(|c| c.peer_pk == pk) {
        std::thread::spawn(move || {
            let _ = c.send(v);
        });
    }
}

/// 이어질 때마다 그 기기가 지금 쓰는 이름으로 맞춘다 (윈도우 기기는 화면 배치 키에도 이름이 들어 있어 같이 옮김)
fn keep_name(app: &AppHandle, pk: &str) {
    let Some(name) = ready().into_iter().find(|c| c.peer_pk == pk).map(|c| c.peer_name.clone()).filter(|n| !n.trim().is_empty() && n != "?") else { return };
    let mut devs = devices(app);
    let Some(d) = devs.iter_mut().find(|d| d.id == pk && d.name != name) else { return };
    let old = std::mem::replace(&mut d.name, name.clone());
    if d.os != "mac" {
        if let Ok(s) = app.store("hera.json") {
            if let Some(mut l) = s.get("link.layout") {
                if let Some(at) = l["at"].as_object_mut() {
                    for k in at.keys().filter(|k| k.starts_with(&format!("{old}:"))).cloned().collect::<Vec<_>>() {
                        let v = at.remove(&k).unwrap_or_default();
                        at.insert(format!("{name}{}", &k[old.len()..]), v);
                    }
                }
                s.set("link.layout", l);
            }
        }
    }
    save_devices(app, &devs);
}

/// 접속 직후: 내 모니터 · 키 매핑 (그 기기에게)
fn hello_after_ready(app: &AppHandle, pk: &str) {
    let mons: Vec<Value> = crate::watch::monitors().into_iter().map(|(id, r, s, p)| json!({ "id": id, "rect": r, "scale": s, "primary": p })).collect();
    send_to(pk, json!({ "t": "monitors", "list": mons }));
    let c = read_cfg(app).1;
    send_to(pk, json!({ "t": "keymap", "preset": c.keymap, "rows": c.key_rows, "ime": c.ime }));
}

/// 기기(pk)에서 온 제어 메시지
fn on_msg(app: &AppHandle, pk: &str, m: &Value) {
    match m["t"].as_str().unwrap_or("") {
        "unpair" => {
            let (a, k) = (crate::app(), pk.to_string());
            std::thread::spawn(move || peer_unpaired(&a, &k)); // 받는 실 밖에서(그 연결을 닫는다)
        }
        // 상대가 연결 해제(0.2.7): 짝은 두고, 이쪽도 [연결] 전까지 다시 걸지 않는다
        "hold" => set_held(app, pk, true),
        "monitors" => {
            let list: Vec<MacMon> = m["list"].as_array().into_iter().flatten().filter_map(|x| Some(MacMon { id: x["id"].as_str()?.to_string(), rect: serde_json::from_value::<[f64; 4]>(x["rect"].clone()).ok().filter(|r| r.iter().all(|v| v.is_finite()) && r[2] >= 1.0 && r[3] >= 1.0)? })).collect();
            let mut devs = devices(app);
            if let Some(d) = devs.iter_mut().find(|d| d.id == pk).filter(|d| !list.is_empty() && d.mons != list) {
                d.mons = list;
                save_devices(app, &devs);
                update_edges(app);
            }
            let _ = app.emit("link-monitors", ());
        }
        // 받는 쪽: 중심 PC 가 알려 준 내 가장자리 구간
        "edges" => {
            let list: Vec<(String, (f64, f64))> = m["list"].as_array().into_iter().flatten().filter_map(|x| Some((x["side"].as_str()?.to_string(), (x["a"].as_f64()?, x["b"].as_f64()?)))).collect();
            *SUB_EDGES.lock().unwrap() = list;
            update_edges(app);
        }
        // 받는 쪽: 중심 PC 의 입력
        #[cfg(windows)]
        "enter" | "leave" | "m" | "b" | "w" | "k" => on_input_msg(app, pk, m),
        // 클립보드 (양쪽): 떠나는 쪽이 바뀐 글만 보낸다
        #[cfg(windows)]
        "clip" => {
            if let Some(t) = m["text"].as_str().filter(|t| t.len() <= CLIP_MAX) {
                if shared(app, "clip") {
                    clip_mark(pk, t);
                    crate::input::clip_set(t);
                    // 노치 알림 3초 — 글 내용은 보이지 않는다(비밀번호일 수 있음)
                    let name = devices(app).into_iter().find(|d| d.id == pk).map(|d| d.name).unwrap_or_else(|| "상대 기기".into());
                    crate::tray::toast(app, "copy", &format!("{name}에서 복사했어요"), &format!("글자 {}자", t.chars().count()));
                }
            }
        }
        // 예전 판의 톡 · 빠른 톡 → 노치 알림 (people::received)
        "talk" | "poke" => {
            let d = devices(app).into_iter().find(|d| d.id == pk);
            let from = if d.as_ref().is_none_or(|d| d.os == "mac") { "mac".to_string() } else { pk.to_string() };
            let name = d.map(|d| d.name).or_else(|| ready().into_iter().find(|c| c.peer_pk == pk).map(|c| c.peer_name.clone())).unwrap_or_else(|| "내 맥".into());
            crate::people::received(app, &from, &name, m)
        }
        _ => {}
    }
}

/// 연결된 가장자리 구간에 끌어 놓기 띠 (파일 채널이 준비됐을 때만)
pub fn update_edges(app: &AppHandle) {
    #[cfg(windows)]
    {
        let segs: Vec<(String, [f64; 4], (f64, f64))> = if read_cfg(app).1.role == "sub" {
            // 받는 쪽: 중심 PC 가 알려 준 내 가장자리 구간 (내 경계 상자 %) → 내 화면 좌표 띠
            if ready().is_empty() {
                vec![]
            } else {
                let b = desk_bbox();
                SUB_EDGES.lock().unwrap().iter().map(|(side, r)| (side.clone(), sub_edge_rect(b, side, *r), *r)).collect()
            }
        } else {
            let on: Vec<String> = ready().iter().map(|c| c.peer_pk.clone()).collect();
            let all = plan(app).1.segs;
            // 이어진 윈도우 기기에게 그 기기 쪽 가장자리 구간을 알려 준다 (그 PC 도 포탈을 띄우게)
            for d in devices(app).iter().filter(|d| d.os == "win" && on.contains(&d.id)) {
                let list: Vec<Value> = all.iter().filter(|g| g.dev == d.id).map(|g| json!({ "side": ll::opposite_side(&g.side), "a": g.mac.0, "b": g.mac.1 })).collect();
                send_to(&d.id, json!({ "t": "edges", "list": list }));
            }
            all.into_iter().filter(|g| on.contains(&g.dev)).map(|g| (g.side, g.edge, g.mac)).collect()
        };
        // 포탈 안내 '놓으면 <기기>로' — 받는 쪽은 중심 PC 이름, 중심은 그 구간의 기기 이름
        let names: Vec<String> = if read_cfg(app).1.role == "sub" {
            vec![app.store("hera.json").ok().and_then(|s| s.get("link.serverName")).and_then(|v| v.as_str().map(String::from)).unwrap_or_else(|| "중심 PC".into()); segs.len()]
        } else {
            let p = plan(app).1.segs;
            segs.iter().map(|(side, e, _)| p.iter().find(|g| &g.side == side && g.edge == *e).map(|g| who(app, &g.dev).0).unwrap_or_default()).collect()
        };
        crate::drag::set_segs(segs.iter().zip(names).map(|((s, e, _), n)| (s.clone(), *e, n)).collect());
        if crate::UI.load(std::sync::atomic::Ordering::Relaxed) {
            crate::edge::set(segs); // 가장자리로 끌어 보내기 띠 (화면이 있을 때만)
        }
        input_plan(app);
    }
    let _ = app;
}

/// 입력 엔진 배치: 중심 PC 에서, 입력을 받을 수 있는 이어진 기기의 구간만
#[cfg(windows)]
fn input_plan(app: &AppHandle) {
    let (on, c) = read_cfg(app);
    // 넘어가기 꺼짐(link.cross = false, 노치 스위치): 연결은 두고 넘어갈 구간만 비운다 → 넘어가 있던 커서도 이 PC 로 돌아온다
    let can: Vec<String> = if on && c.role != "sub" && crate::flag(app, "link.cross", true) { ready().iter().filter(|x| x.input).map(|x| x.peer_pk.clone()).collect() } else { vec![] };
    let (mons, p) = plan(app);
    let segs: Vec<ll::Seg> = p.segs.into_iter().filter(|g| can.contains(&g.dev)).collect();
    let devs = can
        .iter()
        .filter_map(|id| {
            let ms: Vec<&Mon> = mons.iter().filter(|m| &m.dev == id).collect();
            (!ms.is_empty()).then(|| (id.clone(), ms.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, m| [b[0].min(m.rect[0]), b[1].min(m.rect[1]), b[2].max(m.rect[0] + m.rect[2]), b[3].max(m.rect[1] + m.rect[3])])))
        })
        .collect();
    let macs = devices(app).into_iter().filter(|d| d.os == "mac").map(|d| d.id).collect();
    let wins = crate::watch::monitors();
    let park = wins.iter().find(|m| m.3).or(wins.first()).map_or((0, 0), |m| ((m.1[0] + m.1[2] / 2.0) as i32, (m.1[1] + m.1[3] / 2.0) as i32));
    let b = desk_bbox();
    let tap = if crate::flag(app, "link.tap", true) { crate::input::DOUBLE_TAP_MS } else { 0 };
    crate::input::set_plan(b, segs, devs, macs, park, tap);
}

/// 받는 쪽: 중심 PC 와 맞닿은 내 가장자리 구간 (방향, 내 경계 상자 가장자리 % 구간)
static SUB_EDGES: Mutex<Vec<(String, (f64, f64))>> = Mutex::new(Vec::new());

/// 경계 상자 [l, t, r, b] 의 한 가장자리 % 구간 → [x, y, w, h] (두께 0)
pub fn sub_edge_rect(b: [f64; 4], side: &str, r: (f64, f64)) -> [f64; 4] {
    let (w, h) = (b[2] - b[0], b[3] - b[1]);
    let (a, z) = (r.0 / 100.0, r.1 / 100.0);
    match side {
        "left" => [b[0], b[1] + a * h, 0.0, (z - a) * h],
        "right" => [b[2], b[1] + a * h, 0.0, (z - a) * h],
        "up" => [b[0] + a * w, b[1], (z - a) * w, 0.0],
        _ => [b[0] + a * w, b[3], (z - a) * w, 0.0],
    }
}

/// 가장자리로 보낸 파일의 메타(via edge) → 이 PC 가장자리의 화면 좌표 · 방향.
/// 메타는 늘 '상대(원격) 기기 좌표' — 맥이 보냈으면 edge = 맥 쪽 방향, 윈도우 기기가 보냈으면 edge = 이 PC 쪽 방향(그쪽 strip 의 반대) · pos = 보낸 기기 가장자리 %.
/// 받는 쪽(sub)은 자기 경계 상자 가장자리에 바로.
#[cfg(windows)]
fn edge_point(app: &AppHandle, pk: &str, mac: bool, side: &str, pos: f64) -> Option<(f64, f64, &'static str)> {
    if read_cfg(app).1.role == "sub" {
        let b = desk_bbox();
        let p = pos.clamp(0.0, 1.0);
        return Some(match side {
            "left" => (b[0], b[1] + p * (b[3] - b[1]), "left"),
            "up" => (b[0] + p * (b[2] - b[0]), b[1], "up"),
            "down" => (b[0] + p * (b[2] - b[0]), b[3] - 1.0, "down"),
            _ => (b[2] - 1.0, b[1] + p * (b[3] - b[1]), "right"),
        });
    }
    let segs: Vec<_> = plan(app).1.segs.into_iter().filter(|g| g.dev == pk).collect();
    let remote_side = if mac { side } else { ll::opposite_side(side) };
    ll::mac_to_win(&segs, remote_side, pos)
}

/// 가장자리 띠에 놓은 파일 → 그 구간의 기기로 (via edge) + 그 자리에 물결
#[cfg(windows)]
fn edge_drop(app: &AppHandle, files: Vec<String>, mac_side: String, pos: f64, pt: (i32, i32)) {
    // 포탈이 보이면 빨려 들어가는 애니메이션 뒤 JS 가 보낸다 (link_send + edge/pos)
    if crate::drag::portal_drop(app, &files, &mac_side, pos, pt) {
        return;
    }
    let side = ll::nearest_side(desk_bbox(), pt.0 as f64, pt.1 as f64);
    crate::ripple::show(pt.0, pt.1, Some(side), crate::ripple::Kind::Leave);
    // 그 가장자리 구간의 기기
    let dev = plan(app).1.segs.into_iter().filter(|g| ll::opposite_side(&g.side) == mac_side).min_by_key(|g| {
        let e = g.edge;
        let (cx, cy) = (e[0] + e[2] / 2.0, e[1] + e[3] / 2.0);
        ((cx - pt.0 as f64).abs() + (cy - pt.1 as f64).abs()) as i64
    }).map(|g| g.dev);
    let app = crate::app();
    std::thread::spawn(move || {
        let Some(c) = ready().into_iter().find(|c| dev.as_ref().is_none_or(|d| *d == c.peer_pk)) else { return };
        for f in files {
            let _ = c.send_file_meta(Path::new(&f), &sink(&app), json!({ "via": "edge", "edge": mac_side, "pos": pos }));
        }
    });
}

/// 함께 쓰기 스위치: store `link.share.<k>` (없으면 켬). 지금은 clip(클립보드 공유)만
pub fn shared(app: &AppHandle, k: &str) -> bool {
    app.store("hera.json").ok().and_then(|s| s.get("link.share")).and_then(|v| v.get(k).and_then(|b| b.as_bool())).unwrap_or(true)
}

/// 시작 (1번): 입력 엔진 · 가장자리 끌어 놓기 · 상태
pub fn start(app: &AppHandle) {
    let _ = APP.set(app.clone()); // setup = 메인 스레드 (한 번)
    let a = crate::app();
    let _ = lf::RECV_DIR.set(Box::new(move || recv_dir(&a)));
    near_start(&app);
    #[cfg(windows)]
    {
        crate::input::start(
            move |e| {
                std::thread::spawn(move || on_input(crate::app(), e)); // 훅 안에서는 오래 머물지 않는다 · AppHandle 복제 없이
            },
            |pk, v| {
                if let Some(c) = ready().into_iter().find(|c| c.peer_pk == pk) {
                    let _ = c.send(v);
                }
            },
        );
        let a = crate::app();
        crate::edge::on_drop(move |files, side, pos, pt| edge_drop(&a, files, side, pos, pt));
    }
    refresh(&app);
}

/* ── 주변 PC (0.2.2 — link_near) ── */

fn my_pk(app: &AppHandle) -> String {
    lf::hex(&lf::public_of(&files_cfg(app).secret))
}

/// 24811 듣기 + 역할대로 비콘. 메인 = port 넣고 늘(새 기기가 찾게), 서브 = port 없이 이어지기 전까지만.
fn near_start(app: &AppHandle) {
    if crate::sim() {
        return; // 시험판: 사내망에 알리지 않고, 진짜 헤라가 쓸 24811 도 잡지 않는다
    }
    let me = my_pk(app);
    let (a1, a2, a3) = (crate::app(), crate::app(), crate::app());
    let m = me.clone();
    crate::link_near::listen(
        move || m.clone(),
        move || {
            let _ = a1.emit("link-near", near_json(&a1));
            refresh(&a1); // 둘 다 메인 안내
        },
        move |addr, pk, name| {
            // 메인의 초대: 서브로 켜져 있고 아직 안 이어졌으면 그 메인에 접속(숫자 확인은 그 뒤 페어링이 한다)
            let (on, c) = read_cfg(&a2);
            if on && c.role == "sub" && ready().is_empty() {
                eprintln!("link: {name} 의 초대 → {addr}");
                crate::link_near::set_target(addr, Some(pk).filter(|p| !p.is_empty()), false);
            }
        },
    );
    crate::link_near::beacon_loop(move || {
        let (on, c) = read_cfg(&a3);
        if !on {
            return None;
        }
        let msg = if c.role == "sub" {
            ready().is_empty().then(|| crate::link_near::beacon_msg(&c.me, &me, "sub", None))?
        } else {
            crate::link_near::beacon_msg(&c.me, &me, "main", Some(c.file_port))
        };
        Some((msg, beacon_addrs(&a3, &c)))
    });
}

/// 비콘을 직접 보낼 주소(0.2.4): 기억한 상대(link.addrs) · 지난 메인(link.serverAddr) · 서브가 적은 메인 주소.
fn beacon_addrs(app: &AppHandle, c: &Cfg) -> Vec<std::net::IpAddr> {
    let s = app.store("hera.json").ok();
    let mut out: Vec<std::net::IpAddr> = s.as_ref().and_then(|s| s.get("link.addrs")).and_then(|v| serde_json::from_value::<Vec<String>>(v).ok()).unwrap_or_default().iter().filter_map(|x| x.parse().ok()).collect();
    out.extend(s.as_ref().and_then(|s| s.get("link.serverAddr")).and_then(|v| v.as_str()?.parse::<std::net::IpAddr>().ok()));
    out.extend(c.server.trim().split(':').next().and_then(|h| h.parse::<std::net::IpAddr>().ok()));
    out.sort();
    out.dedup();
    out
}

/// 주소 기억(0.2.4 — 주소로 [연결]했거나 이어진 상대). 새것부터 8개. 다음부터 그 주소로도 비콘을 보내 서브넷이 달라도 목록에 뜬다.
fn remember_addr(app: &AppHandle, ip: std::net::IpAddr) {
    if ip.is_loopback() || ip.is_unspecified() {
        return;
    }
    let Ok(s) = app.store("hera.json") else { return };
    let mut l: Vec<String> = s.get("link.addrs").and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
    let ip = ip.to_string();
    if l.first() == Some(&ip) {
        return;
    }
    l.retain(|x| *x != ip);
    l.insert(0, ip);
    l.truncate(8);
    s.set("link.addrs", json!(l));
}

/// 제어 통로 `near`: 주변 PC — 내 역할에서 연결할 수 있는 쪽(메인 → 서브, 서브 → 메인)과 같은 역할(둘 다 메인 안내).
/// state: connected | known(짝 맺은 적 있음) | available | same(같은 역할이라 못 이음)
pub fn near_json(app: &AppHandle) -> Value {
    let c = read_cfg(app).1;
    let mine = if c.role == "sub" { "sub" } else { "main" };
    let on: Vec<String> = ready().iter().map(|x| x.peer_pk.clone()).collect();
    let server = app.store("hera.json").ok().and_then(|s| s.get("link.serverPk")).and_then(|v| v.as_str().map(String::from));
    let devs: Vec<String> = devices(app).into_iter().map(|d| d.id).collect();
    json!(crate::link_near::list()
        .iter()
        .map(|n| {
            let known = devs.contains(&n.pk) || server.as_deref() == Some(n.pk.as_str());
            let state = if on.contains(&n.pk) { "connected" } else if n.role == mine { "same" } else if known { "known" } else { "available" };
            json!({ "pk": n.pk, "name": n.name, "os": n.os, "role": n.role, "ip": n.ip.to_string(), "bars": crate::link_near::bars(n), "state": state })
        })
        .collect::<Vec<_>>())
}

/// [연결] (제어 통로 link_connect): pk = 주변 목록의 PC, ip = 주소로 추가.
/// 메인 → 그 서브에게 초대(서브가 접속해 온다), 서브 → 그 메인에 접속. 그 뒤는 숫자 확인 페어링(아는 사이면 바로).
pub fn connect_to(app: &AppHandle, pk: Option<&str>, ip: Option<&str>) -> Result<(), String> {
    let (on, c) = read_cfg(app);
    if !on {
        return Err("연결이 꺼져 있어요 — 먼저 켜 주세요".into());
    }
    let target = match (pk, ip) {
        (Some(pk), _) => {
            set_held(app, pk, false); // 연결 해제를 거둔다 (0.2.7)
            let s = app.store("hera.json").ok();
            let get = |k: &str| s.as_ref().and_then(|s| s.get(k)).and_then(|v| v.as_str().map(String::from));
            // 서브의 짝 메인: 비콘이 안 들려도 지난 주소로
            let last = || (c.role == "sub" && get("link.serverPk").as_deref() == Some(pk)).then(|| get("link.serverAddr")?.parse().ok()).flatten().map(|ip| (ip, Some(c.file_port), "main".to_string()));
            crate::link_near::list().into_iter().find(|n| n.pk == pk).map(|n| (n.ip, n.port, n.role)).or_else(last).ok_or("지금 주변에 없어요")?
        }
        (None, Some(ip)) => {
            let host = ip.trim().split(':').next().unwrap_or("").to_string();
            use std::net::ToSocketAddrs;
            let a = format!("{host}:{}", c.file_port).to_socket_addrs().ok().and_then(|mut i| i.find(|a| a.is_ipv4())).ok_or("IP 주소를 확인해 주세요 (예: 192.168.0.12)")?;
            remember_addr(app, a.ip());
            set_held_all(app, vec![]); // ponytail: 주소로 이으면 누구인지 몰라 연결 해제를 다 거둔다
            (a.ip(), Some(c.file_port), String::new())
        }
        _ => return Err("pk 또는 ip 가 필요해요".into()),
    };
    if c.role == "sub" {
        if target.2 == "sub" {
            return Err("그 PC도 서브예요 — 한 대는 메인으로 켜야 해요".into());
        }
        crate::link_near::set_target(std::net::SocketAddr::new(target.0, target.1.unwrap_or(c.file_port)), pk.map(String::from), true);
        Ok(())
    } else {
        if target.2 == "main" {
            return Err("그 PC도 메인이에요 — 한 대를 서브로 켜 주세요".into());
        }
        crate::link_near::invite(target.0, &c.me, &my_pk(app), c.file_port)
    }
}

/* ── 입력 · 클립보드 ── */

/// 기기와 마지막으로 맞춘 클립보드 글 (같은 글을 다시 보내지 않게)
static CLIP: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());
const CLIP_MAX: usize = 512 * 1024;

fn clip_synced(dev: &str) -> Option<String> {
    CLIP.lock().unwrap().iter().find(|c| c.0 == dev).map(|c| c.1.clone())
}

fn clip_mark(dev: &str, text: &str) {
    let mut c = CLIP.lock().unwrap();
    c.retain(|x| x.0 != dev);
    c.push((dev.to_string(), text.to_string()));
}

/// 화면을 떠날 때: 내 클립보드가 그 기기와 맞춘 뒤 바뀌었으면 보낸다
#[cfg(windows)]
fn clip_push(app: &AppHandle, dev: &str) {
    if !shared(app, "clip") {
        return;
    }
    if let Some(t) = crate::input::clip_get().filter(|t| !t.is_empty() && t.len() <= CLIP_MAX) {
        if clip_synced(dev).as_deref() != Some(t.as_str()) {
            clip_mark(dev, &t);
            send_to(dev, json!({ "t": "clip", "text": t }));
        }
    }
}

/// 중심 PC: 입력 엔진이 알린 일 (넘어감 · 돌아옴 · 맥에서 한/영)
#[cfg(windows)]
fn on_input(app: &AppHandle, e: crate::input::Event) {
    use crate::input::Event;
    match e {
        Event::Crossed { dev, enter, x, y } => {
            let name = who(app, &dev).0;
            set(app, |s| s.on_peer = enter);
            let _ = app.emit("link-switch", json!({ "to": if enter { name } else { read_cfg(app).1.me }, "onPeer": enter }));
            if enter {
                crossing_fx(app, true, None);
                clip_push(app, &dev);
            } else {
                crossing_fx(app, false, Some((x, y)));
            }
        }
        Event::Hangul { dev } => {
            crate::log_to("input.log", "보냄 맥 한/영 전환 (ime toggle)");
            send_to(&dev, json!({ "t": "ime", "action": "toggle" }))
        }
        // 두 번 툭 첫 닿음: 그 가장자리 띠만 잠깐 빛난다(물결 없음 — 넘어간 것처럼 보이지 않게)
        Event::Armed { side, x, y } => {
            if crate::UI.load(std::sync::atomic::Ordering::Relaxed) {
                let mons: Vec<([i32; 4], f64)> = crate::watch::monitors().iter().map(|(_, r, s, _)| ([r[0] as i32, r[1] as i32, r[2] as i32, r[3] as i32], *s)).collect();
                if let Some(sd) = crate::crossing::Side::parse(&side) {
                    crate::ripple::show_crossing(x, y, sd.name(), crate::ripple::Kind::Arm, crate::crossing::wall_for(sd, (x, y), &mons));
                }
            }
        }
        Event::Display => {
            for c in ready() {
                hello_after_ready(app, &c.peer_pk); // 내 모니터를 다시 알린다
            }
            apply();
        }
    }
}

/// 받는 쪽: 중심 PC 가 보낸 입력 (중심 PC 연결에서 온 것만)
#[cfg(windows)]
fn on_input_msg(app: &AppHandle, pk: &str, m: &Value) {
    let server = app.store("hera.json").ok().and_then(|s| s.get("link.serverPk")).and_then(|v| v.as_str().map(String::from));
    let (on, c) = read_cfg(app);
    if !on || c.role != "sub" || server.as_deref() != Some(pk) {
        return;
    }
    crate::input::inject(m);
    match m["t"].as_str().unwrap_or("") {
        "enter" => crossing_fx(app, false, Some(crate::input::cursor())),
        "leave" => {
            crossing_fx(app, true, None);
            clip_push(app, pk);
        }
        _ => {}
    }
}


/* ── 파일 채널 연결 (link_files) ── */
use crate::link_files::{self as lf, Conn};
use std::sync::Arc;

/// 이어진 기기들의 파일 채널 (기기마다 하나 — 같은 기기가 다시 붙으면 예전 것을 닫는다)
static CONNS: Mutex<Vec<Arc<Conn>>> = Mutex::new(Vec::new());
/// 숫자 확인을 기다리는 새 기기 연결 (한 번에 하나)
static PAIRING: Mutex<Option<Arc<Conn>>> = Mutex::new(None);
/// 지금 숫자 확인 중인 기기 {name, code} (제어 통로 status.pairing — ARA 를 늦게 켜도 확인 카드를 띄우게)
static PAIR_INFO: Mutex<Option<Value>> = Mutex::new(None);
static FILES: OnceLock<()> = OnceLock::new();

pub fn pairing() -> Value {
    PAIR_INFO.lock().unwrap().clone().unwrap_or(Value::Null)
}

/// 준비된 연결들
pub fn ready() -> Vec<Arc<Conn>> {
    CONNS.lock().unwrap().iter().filter(|c| c.is_ready()).cloned().collect()
}

/// 그 연결 상대의 (이름, 맥인가): 기기 목록 > 받는 쪽이면 중심 PC 이름 > 연결이 알려 준 이름
pub fn who(app: &AppHandle, pk: &str) -> (String, bool) {
    let c = read_cfg(app).1;
    if let Some(d) = devices(app).into_iter().find(|d| d.id == pk) {
        return (d.name, d.os == "mac");
    }
    let s = app.store("hera.json").ok();
    if c.role == "sub" && s.as_ref().and_then(|s| s.get("link.serverPk")).and_then(|v| v.as_str().map(|x| x == pk)) == Some(true) {
        let n = s.and_then(|s| s.get("link.serverName")).and_then(|v| v.as_str().map(String::from)).unwrap_or_else(|| "중심 PC".into());
        return (n, false);
    }
    let n = ready().into_iter().find(|x| x.peer_pk == pk).map(|x| x.peer_name.clone()).unwrap_or_else(|| "연결된 PC".into());
    (n, false)
}

/// 이어진 기기 (pk, 이름, os) — 패널 · 보낼 곳 목록
pub fn connected(app: &AppHandle) -> Vec<(String, String, String)> {
    let devs = devices(app);
    ready()
        .iter()
        .map(|c| {
            let d = devs.iter().find(|d| d.id == c.peer_pk);
            (c.peer_pk.clone(), d.map_or(c.peer_name.clone(), |d| d.name.clone()), d.map_or("mac".into(), |d| d.os.clone()))
        })
        .collect()
}

pub(crate) fn files_cfg(app: &AppHandle) -> lf::Config {
    let s = app.store("hera.json").ok();
    let get = |k: &str| s.as_ref().and_then(|s| s.get(k)).and_then(|v| v.as_str().map(String::from));
    // 장기 X25519 키: 처음 한 번 만들어 store 에 (hera.json 은 사용자 프로필 안)
    let secret = get("link.key").and_then(|k| lf::unhex32(&k)).unwrap_or_else(|| {
        let k = lf::random32();
        if let Some(s) = &s {
            s.set("link.key", lf::hex(&k));
        }
        k
    });
    lf::Config {
        name: read_cfg(app).1.me,
        secret,
        known_peer: get("link.peerPk").and_then(|k| lf::unhex32(&k)),
        // 여러 기기: 짝을 맞춘 기기들의 키 (받는 쪽이면 중심 PC 키)
        known: devices(app).iter().filter_map(|d| lf::unhex32(&d.id)).chain(get("link.serverPk").and_then(|k| lf::unhex32(&k))).collect(),
        engine_fp: String::new(),
        downloads: recv_dir(app),
        accept_any: false,
    }
}

/// 기본 받는 폴더 (다운로드\Hera)
pub fn default_dir(app: &AppHandle) -> std::path::PathBuf {
    app.path().download_dir().unwrap_or_else(|_| std::env::temp_dir()).join("Hera")
}

/// 받는 폴더: 사용자가 고른 `files.dir`, 없으면 기본. 고른 폴더가 없어졌으면 설정을 지우고 알린 뒤 기본으로 돌아간다
/// (그대로 두면 받을 때 그 경로를 새로 만들어 버린다 — 지운 폴더가 되살아남).
pub fn recv_dir(app: &AppHandle) -> std::path::PathBuf {
    let def = default_dir(app);
    let Ok(s) = app.store("hera.json") else { return def };
    let Some(d) = s.get("files.dir").and_then(|v| v.as_str().map(std::path::PathBuf::from)).filter(|p| !p.as_os_str().is_empty()) else { return def };
    if d.is_dir() {
        return d;
    }
    s.delete("files.dir");
    let _ = s.save();
    let gone = d.display().to_string();
    crate::tray::toast(app, "fail", "받는 폴더가 없어졌어요", &format!(r"{gone} · 다운로드\Hera로 돌아왔어요"));
    let _ = app.emit("files-dir", json!({ "gone": gone, "dir": def.display().to_string() }));
    def
}

/// 보내는 파일 이름 (전송 id → 이름) — '보냈어요' 알림에 쓴다
static OUT_NAMES: Mutex<Vec<(u32, String)>> = Mutex::new(Vec::new());

/// 연결 하나의 이벤트 처리 (pk = 그 연결의 상대 — Peer 이벤트로 안다)
fn sink(_app: &AppHandle) -> lf::Sink {
    let app = crate::app();
    let me = Arc::new(Mutex::new(String::new()));
    Arc::new(move |e: lf::Event| {
        if let lf::Event::Peer { pk, .. } = &e {
            *me.lock().unwrap() = pk.clone();
        }
        let pk = me.lock().unwrap().clone();
        if let lf::Event::Peer { state, name, code, pk } = &e {
            let mut p = PAIR_INFO.lock().unwrap();
            if state == "pairing" {
                *p = Some(json!({ "name": name, "code": code, "pk": pk, "wait": WAIT_MAIN.load(std::sync::atomic::Ordering::Relaxed) }));
            } else if p.as_ref().is_some_and(|v| v["pk"] == *pk) {
                *p = None; // 그 기기가 준비됨 · 닫힘 (다른 기기 연결의 소식은 건드리지 않는다)
                crate::watch::notch_alert_drop("pair", "link");
            }
        }
        match &e {
            lf::Event::Peer { state, name, code, .. } if state == "pairing" => {
                let num = format!("숫자 {} {}", &code[..code.len().min(3)], &code[code.len().min(3)..]);
                if WAIT_MAIN.load(std::sync::atomic::Ordering::Relaxed) {
                    // 이쪽(서브)은 이미 확인함 — 답은 메인에서. 단추 없는 잠깐 알림
                    crate::tray::toast_with(&app, "conn", &format!("{name} 연결 확인 중"), &format!("{num} · 메인에서 확인해요"), "");
                } else {
                    crate::tray::toast_with(&app, "pair", &format!("{name} 연결 확인"), &num, "link");
                }
            }
            lf::Event::Xfer { dir, id, name, .. } if dir == "out" => {
                let mut n = OUT_NAMES.lock().unwrap();
                if !n.iter().any(|(i, _)| i == id) {
                    n.push((*id, name.clone()));
                }
            }
            lf::Event::Sent { id, ok, error } => {
                let name = {
                    let mut n = OUT_NAMES.lock().unwrap();
                    n.iter().position(|(i, _)| i == id).map(|i| n.remove(i).1).unwrap_or_default()
                };
                if *ok {
                    let (to, _) = who(&app, &pk);
                    crate::tray::toast(&app, "sent", &format!("{to}에 보냈어요"), &format!(r"{name} · 상대 선반과 다운로드\Hera"));
                } else {
                    crate::tray::toast(&app, "fail", "보내지 못했어요", error);
                }
            }
            lf::Event::Paired { pk, name, .. } if read_cfg(&app).1.role == "sub" => {
                // 받는 쪽: 중심 PC 를 기억한다 (그 연결에서 온 입력만 받는다)
                if let Ok(s) = app.store("hera.json") {
                    s.set("link.serverPk", pk.clone());
                    s.set("link.serverName", name.clone());
                }
                register_person(&app, pk, name);
            }
            lf::Event::Paired { pk, name, os, .. } => {
                // 기기 목록에 더한다: 맥은 자리 표시("mac")를 이 맥으로, 윈도우는 새 기기로 (같은 키면 갱신)
                let mut devs = devices(&app);
                devs.retain(|d| d.id != *pk && !(os == "mac" && d.id == "mac"));
                devs.push(Dev { id: pk.clone(), name: name.clone(), os: os.clone(), mons: vec![] });
                save_devices(&app, &devs);
                if let Ok(s) = app.store("hera.json") {
                    if os == "mac" {
                        s.set("link.peerPk", pk.clone());
                        s.set("link.peerName", name.clone());
                    }
                }
                if os == "win" {
                    register_person(&app, pk, name);
                }
            }
            lf::Event::Received { path, meta, .. } => {
                let (from, mac) = who(&app, &pk);
                crate::shelve(&app, std::slice::from_ref(path), if mac { "mac" } else { &from }); // 받은 파일 → 선반 (다운로드\Hera 에도 있음)
                let name = Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                // 받는 포탈 (시안 recv-portal): 맥 가장자리로 보냈으면 이어진 PC 가장자리 그 자리, 아니면 트레이 아이콘 위.
                // 파일이 트레이 아이콘으로 들어간 뒤 알림 카드. 전체화면 앱 중이면 애니메이션 없이 (알림도 tray::toast 가 거른다).
                #[cfg(windows)]
                let shown = !crate::watch::FULLSCREEN.load(std::sync::atomic::Ordering::Relaxed) && {
                    let edge = (meta["via"] == "edge")
                        .then(|| meta["edge"].as_str().zip(meta["pos"].as_f64()))
                        .flatten()
                        .and_then(|(side, pos)| edge_point(&app, &pk, mac, side, pos));
                    crate::drag::recv_portal(&app, edge, &name)
                };
                #[cfg(not(windows))]
                let shown = false;
                let _ = meta;
                let sub = format!(r"{name} · 선반과 다운로드\Hera에 있어요");
                let file = path.clone();
                if shown {
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_millis(1900));
                        crate::tray::toast_with(crate::app(), "recv", &format!("{from}에서 파일을 받았어요"), &sub, &file);
                    });
                } else {
                    crate::tray::toast_with(&app, "recv", &format!("{from}에서 파일을 받았어요"), &sub, &file);
                }
            }
            lf::Event::Msg { msg } => on_msg(&app, &pk, msg),
            lf::Event::Peer { state, .. } if state == "ready" => {
                let k = pk.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(50)); // CONNS 등록 뒤
                    let a = crate::app();
                    keep_name(a, &k);
                    hello_after_ready(a, &k);
                    refresh(a);
                    let _ = a.emit("link-devices", ());
                });
            }
            lf::Event::Peer { state, .. } if state == "closed" => {
                #[cfg(windows)]
                if read_cfg(&app).1.role == "sub" {
                    crate::input::inject(&json!({ "t": "leave" }));
                }
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(50));
                    let a = crate::app();
                    refresh(a);
                    let _ = a.emit("link-devices", ());
                });
            }
            _ => {}
        }
        let mut v = serde_json::to_value(&e).unwrap_or(Value::Null);
        if matches!(&e, lf::Event::Peer { state, .. } if state == "pairing") && WAIT_MAIN.load(std::sync::atomic::Ordering::Relaxed) {
            v["wait"] = json!(true); // 서브: 메인의 [허락]을 기다린다(이쪽 확인 단추 없음)
        }
        let _ = app.emit("link-files", v);
    })
}

/// 서브가 사람이 고른 메인에 접속 중(숫자 확인은 메인만). files_client 한 실만 쓴다.
static WAIT_MAIN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// 서브: 메인에 붙지 못한 이유 한 줄(상태 detail — 이어지면 지운다)
static LINK_ERR: Mutex<String> = Mutex::new(String::new());

fn link_err(app: &AppHandle, e: String) {
    let changed = {
        let mut l = LINK_ERR.lock().unwrap();
        let ch = *l != e;
        *l = e;
        ch
    };
    if changed {
        refresh(app);
    }
}

/// 적은 메인 주소("1.2.3.4" · "1.2.3.4:24810" · 이름) → 접속할 곳(포트 없으면 파일 채널 포트)
fn typed_addr(typed: &str, port: u16) -> Option<std::net::SocketAddr> {
    use std::net::ToSocketAddrs;
    let t = typed.trim();
    let with = if t.contains(':') { t.to_string() } else { format!("{t}:{port}") };
    with.to_socket_addrs().ok().and_then(|mut i| i.find(|a| a.is_ipv4()))
}

/// 접속 실패 → 사람 말 한 줄(시간 초과 = 방화벽·다른 망일 때가 많다)
pub fn connect_err(a: &std::net::SocketAddr, e: &std::io::Error) -> String {
    use std::io::ErrorKind::*;
    let ip = a.ip();
    match e.kind() {
        ConnectionRefused => format!("{ip}에 연결하지 못했어요 — 그 PC에서 헤라가 메인으로 켜져 있는지 확인해 주세요"),
        TimedOut | WouldBlock => format!("{ip}이(가) 답하지 않아요 — 메인 PC 방화벽이 헤라를 막았거나 다른 망이에요"),
        UnexpectedEof | ConnectionReset | ConnectionAborted => format!("{ip}이(가) 연결을 받지 않았어요 — 그 PC를 메인으로 켜 주세요"),
        InvalidData => format!("{ip}의 헤라 판이 달라요 — 두 PC 모두 업데이트해 주세요"),
        _ => format!("{ip}에 연결하지 못했어요 — {e}"),
    }
}

/// 서브가 메인 주소를 바꿨을 때(settings_set cfg.server): 기다리지 않고 바로 그 주소로 간다
pub fn server_changed(app: &AppHandle) {
    let c = read_cfg(app).1;
    LINK_ERR.lock().unwrap().clear();
    if c.role == "sub" && !c.server.trim().is_empty() {
        match typed_addr(&c.server, c.file_port) {
            Some(a) => crate::link_near::set_target(a, None, true),
            None => *LINK_ERR.lock().unwrap() = format!("메인 PC 주소({})를 찾지 못했어요 — IP를 확인해 주세요", c.server.trim()),
        }
    }
    refresh(app);
}

/// 상대가 짝을 풀었다(0.2.5 "unpair" 메시지): 이쪽에서도 그 상대를 잊고(기기·메인 짝·적은 메인 주소·사람) 연결을 닫는다
fn peer_unpaired(app: &AppHandle, pk: &str) {
    if let Ok(s) = app.store("hera.json") {
        if s.get("link.serverPk").and_then(|v| v.as_str().map(String::from)).as_deref() == Some(pk) {
            s.delete("link.serverPk");
            s.delete("link.serverName");
            s.delete("link.serverAddr");
            // 적은 메인 주소도 비운다 — 남겨 두면 곧바로 다시 붙어 메인에 숫자 확인을 또 띄운다
            if let Some(mut cfg) = s.get("link.cfg").filter(|v| v["server"].as_str().is_some_and(|x| !x.is_empty())) {
                cfg["server"] = json!("");
                s.set("link.cfg", cfg);
            }
            *LINK_ERR.lock().unwrap() = "메인 PC가 짝을 풀었어요 — 다시 이으려면 메인 PC 주소를 적어요".into();
        }
        let _ = s.save();
    }
    let mut devs = devices(app);
    let n = devs.len();
    devs.retain(|d| d.id != pk);
    if devs.len() != n {
        save_devices(app, &devs);
    }
    crate::people::people_forget(pk.to_string());
    for c in CONNS.lock().unwrap().iter().filter(|c| c.peer_pk == pk) {
        c.close();
    }
    apply();
}

/// 파일 채널 서버: 링크가 켜질 때 1번 시작 (Hera 수명 동안 유지). 꺼져 있는 동안 들어온 접속은 바로 닫는다.
/// ponytail: 포트 변경은 Hera 재시작 후 반영 — 자주 바꾸면 리스너 재생성으로
pub fn files_start(app: &AppHandle) {
    if !read_cfg(app).0 {
        return;
    }
    // 역할을 바꾸면 그 역할의 채널을 (한 번) 시작한다 — 다른 역할의 것은 스스로 쉰다
    if read_cfg(app).1.role == "sub" {
        static CLIENT: OnceLock<()> = OnceLock::new();
        if CLIENT.set(()).is_ok() {
            files_client(app);
        }
        return;
    }
    if FILES.set(()).is_err() {
        return;
    }
    let port = read_cfg(app).1.file_port;
    let at = if crate::sim() { std::net::Ipv4Addr::LOCALHOST } else { std::net::Ipv4Addr::UNSPECIFIED }; // 시험판은 이 PC 안에서만
    let listener = match std::net::TcpListener::bind((at, port)) {
        Ok(l) => l,
        Err(e) => {
            set(app, |s| s.detail = format!("파일을 주고받을 포트 {port}를 열 수 없어요: {e}"));
            return;
        }
    };
    let a = crate::app();
    std::thread::spawn(move || {
        for st in listener.incoming().flatten() {
            let (on, c) = read_cfg(&a);
            if !on || c.role == "sub" {
                continue; // 꺼져 있거나 받는 쪽인 동안 들어온 접속은 닫는다 (drop)
            }
            let peer = st.peer_addr().ok().map(|x| x.ip());
            std::thread::spawn(move || {
                let on_conn = |c: Option<Arc<Conn>>| {
                    // 연결 해제한 기기(0.2.7): 짝은 두고 [연결] 전까지 받지 않는다 (옛 서브는 계속 다시 걸어온다)
                    if let Some(c) = c.as_ref().filter(|c| c.is_ready() && held(&a).contains(&c.peer_pk)) {
                        c.close();
                        return;
                    }
                    if let (Some(ip), Some(true)) = (peer, c.as_ref().map(|c| c.is_ready())) {
                        remember_addr(&a, ip);
                    }
                    let mut all = CONNS.lock().unwrap();
                    match c {
                        Some(c) if c.is_ready() => {
                            // 같은 기기가 다시 붙음 → 예전 연결은 닫는다 (다른 기기는 그대로)
                            for old in all.iter().filter(|o| o.peer_pk == c.peer_pk && !Arc::ptr_eq(o, &c)) {
                                old.close();
                            }
                            let again = all.iter().any(|o| o.peer_pk == c.peer_pk);
                            all.retain(|o| o.peer_pk != c.peer_pk);
                            let pk = c.peer_pk.clone();
                            all.push(c);
                            drop(all);
                            // 끊긴 줄 모르는 사이 다시 붙음: 커서가 아직 그 기기에 있는 걸로 남아 있다 → 이 PC 로 데려온다
                            #[cfg(windows)]
                            if again {
                                crate::input::home(&pk);
                            }
                            let _ = (again, pk);
                        }
                        Some(c) => {
                            if let Some(old) = PAIRING.lock().unwrap().replace(c) {
                                old.close();
                            }
                        }
                        None => all.retain(|o| o.is_ready()),
                    }
                };
                if let Err(e) = lf::run(st, true, &files_cfg(&a), sink(&a), &on_conn) {
                    eprintln!("link: {e}");
                }
            });
        }
    });
    // 비콘은 link_near::beacon_loop 하나가 역할대로 보낸다(0.2.2 — 메인·서브 모두, 서브는 port 없이)
}

/// 받는 쪽: 중심 PC 의 파일 채널에 접속해 둔다 (끊기면 2→4→…30초 뒤 다시). 주소 = 설정에 적은 것, 없으면 비콘으로 찾기
fn files_client(_app: &AppHandle) {
    let app = crate::app();
    std::thread::spawn(move || {
        let mut wait = 2u64;
        loop {
            let (on, c) = read_cfg(&app);
            let mut soon = false;
            if on && c.role == "sub" {
                // 접속할 메인(0.2.2): 사람이 고름·메인의 초대 > 적은 주소 > 주변에 들리는 아는 메인 > 지난 주소(아는 메인일 때).
                // 처음 보는 메인에는 저절로 붙지 않는다 — 사무실에선 남의 PC 일 수 있다. 누군가 [연결]을 눌러야 한다.
                let typed = c.server.trim().to_string();
                let store = app.store("hera.json").ok();
                let known = store.as_ref().and_then(|s| s.get("link.serverPk")).and_then(|v| v.as_str().map(String::from));
                // mine = 이 PC 사람이 고른 메인(적은 주소·[연결]) — 숫자 확인은 메인 쪽 [허락]만으로(deskflow 처럼, 0.2.5)
                let (addr, mine) = if let Some((a, _, m)) = crate::link_near::take_target() {
                    set_held_all(&app, vec![]); // [연결]·초대·새 주소 = 연결 해제를 거둔다
                    (Some(a), m)
                } else if known.as_ref().is_some_and(|k| held(&app).contains(k)) {
                    (None, false) // 연결 해제한 메인: [연결]·새 주소를 적을 때까지 다시 걸지 않는다
                } else if !typed.is_empty() {
                    let a = typed_addr(&typed, c.file_port);
                    if a.is_none() {
                        link_err(&app, format!("메인 PC 주소({typed})를 찾지 못했어요 — IP를 확인해 주세요"));
                    }
                    (a, true)
                } else if let Some(n) = known.as_ref().and_then(|k| crate::link_near::list().into_iter().find(|n| n.role == "main" && &n.pk == k)) {
                    (n.port.map(|p| std::net::SocketAddr::new(n.ip, p)), false)
                } else if known.is_some() {
                    (store.as_ref().and_then(|s| s.get("link.serverAddr")).and_then(|v| v.as_str()?.parse::<std::net::IpAddr>().ok()).map(|ip| std::net::SocketAddr::new(ip, c.file_port)), false)
                } else {
                    (None, false)
                };
                if let Some(a) = addr {
                    if let Ok(s) = app.store("hera.json") {
                        if s.get("link.serverAddr").and_then(|v| v.as_str().map(String::from)).as_deref() != Some(&a.ip().to_string()) {
                            s.set("link.serverAddr", a.ip().to_string());
                        }
                    }
                    let met = std::cell::Cell::new(false);
                    let on_conn = |cn: Option<Arc<Conn>>| {
                        met.set(true);
                        let mut all = CONNS.lock().unwrap();
                        match cn {
                            Some(cn) if cn.is_ready() => {
                                LINK_ERR.lock().unwrap().clear();
                                all.retain(|o| o.peer_pk != cn.peer_pk);
                                all.push(cn);
                            }
                            // 사람이 고른 메인: 이쪽 확인은 바로(메인 화면의 [허락]이 짝을 정한다)
                            Some(cn) if mine => cn.confirm(true),
                            Some(cn) => {
                                if let Some(old) = PAIRING.lock().unwrap().replace(cn) {
                                    old.close();
                                }
                            }
                            None => all.retain(|o| o.is_ready()),
                        }
                    };
                    let started = Instant::now();
                    WAIT_MAIN.store(mine, std::sync::atomic::Ordering::Relaxed);
                    if let Err(e) = lf::connect(a, &files_cfg(&app), sink(&app), &on_conn) {
                        eprintln!("link client: {e}");
                        link_err(&app, connect_err(&a, &e));
                    }
                    WAIT_MAIN.store(false, std::sync::atomic::Ordering::Relaxed);
                    // 짝 맺은 메인이 꺼짐 · 절전이면 3초마다 다시 건다(켜지면 바로 이어지게).
                    // 만나자마자 끊기면(메인이 연결 해제 · 짝 거절) 예전처럼 점점 천천히
                    soon = known.is_some() && (!met.get() || started.elapsed() > Duration::from_secs(10));
                }
            }
            if soon {
                wait = 3;
            }
            // 기다리는 동안 [연결]·초대가 오면 바로 간다
            for _ in 0..wait {
                if crate::link_near::has_target() {
                    wait = 1;
                    break;
                }
                std::thread::sleep(Duration::from_secs(1));
            }
            wait = (wait * 2).min(30);
        }
    });
}

/* ── 연결 해제 (0.2.7): 짝은 두고 연결만 끊는다. [연결]·초대·새 메인 주소 전까지 저절로 다시 붙지 않는다 ── */

/// 연결 해제한 상대 pk (link.held)
pub fn held(app: &AppHandle) -> Vec<String> {
    app.store("hera.json").ok().and_then(|s| s.get("link.held")).and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default()
}

fn set_held_all(app: &AppHandle, h: Vec<String>) {
    if let Ok(s) = app.store("hera.json") {
        if s.get("link.held").and_then(|v| serde_json::from_value::<Vec<String>>(v).ok()).unwrap_or_default() != h {
            s.set("link.held", json!(h));
            let _ = s.save();
        }
    }
}

fn set_held(app: &AppHandle, pk: &str, on: bool) {
    let mut h: Vec<String> = held(app).into_iter().filter(|k| k != pk).collect();
    if on {
        h.push(pk.to_string());
    }
    set_held_all(app, h);
}

/// [연결 해제]: 메인은 그 기기를, 서브는 메인을 (pk). 상대에게 "hold" 를 보내 그쪽도 다시 걸지 않게 하고 닫는다
pub fn disconnect(app: &AppHandle, pk: &str) {
    set_held(app, pk, true);
    crate::log_to("control.log", &format!("disconnect {}", pk.chars().take(8).collect::<String>()));
    let conns: Vec<Arc<Conn>> = CONNS.lock().unwrap().iter().filter(|c| c.peer_pk == pk).cloned().collect();
    std::thread::spawn(move || {
        for c in conns {
            let _ = c.send(json!({ "t": "hold" }));
            c.close();
        }
        apply();
    });
}

pub fn pair_confirm(ok: bool) {
    *PAIR_INFO.lock().unwrap() = None;
    crate::watch::notch_alert_drop("pair", "link");
    if let Some(c) = PAIRING.lock().unwrap().take() {
        c.confirm(ok);
    }
}

/// 기기 빼기 (id 없으면 모두 — 예전 '페어링 해제'). 맥을 빼면 맥 자리 표시로 돌아간다
/// 0.2.6: 저장소만 바로 고치고(곧장 저장) 답한다 — 상대에게 알리기·연결 닫기·상태 다시 그리기는 뒤 스레드에서.
/// 0.2.5 는 이걸 다 한 뒤에 답해서, 그 사이 어디선가 막히면 ARA 가 20초 뒤 "답하지 않아요"를 띄우고 빼기도 안 된 것처럼 보였다.
pub fn unpair(app: &AppHandle, id: Option<String>) {
    let short = |k: &str| k.chars().take(8).collect::<String>();
    let mut forget: Vec<String> = vec![]; // 상대에게 "unpair" 를 보내고 닫을 pk · 사람에서도 지울 pk
    if let Ok(s) = app.store("hera.json") {
        // 서브: 짝 맺은 메인을 푼다(다음엔 숫자 확인부터) — 모두 빼기에도 든다
        let spk = s.get("link.serverPk").and_then(|v| v.as_str().map(String::from));
        if let Some(spk) = spk.filter(|k| id.as_ref().is_none_or(|i| i == k)) {
            s.delete("link.serverPk");
            s.delete("link.serverName");
            s.delete("link.serverAddr");
            if let Some(mut cfg) = s.get("link.cfg").filter(|v| v["server"].as_str().is_some_and(|x| !x.is_empty())) {
                cfg["server"] = json!(""); // 짝을 풀었으니 적은 메인 주소로 다시 붙지 않는다
                s.set("link.cfg", cfg);
            }
            forget.push(spk);
        }
    }
    let mut devs = devices(app);
    let gone: Vec<Dev> = devs.iter().filter(|d| id.as_ref().is_none_or(|i| *i == d.id)).cloned().collect();
    devs.retain(|d| !gone.contains(d));
    if gone.iter().any(|d| d.os == "mac") {
        if let Ok(s) = app.store("hera.json") {
            s.delete("link.peerPk");
            s.delete("link.peerName");
        }
        // 0.2.4: 맥을 빼도 자리 표시를 다시 넣지 않는다(빼면 빠진다 — 다시 쓰려면 짝을 새로 맞춘다)
    }
    forget.extend(gone.iter().map(|d| d.id.clone()));
    set_held_all(app, held(app).into_iter().filter(|k| !forget.contains(k)).collect());
    save_devices(app, &devs); // 곧장 파일로(save_devices 가 저장)
    crate::log_to("control.log", &format!("unpair {} → {} gone", id.as_deref().map(short).unwrap_or_else(|| "all".into()), forget.len()));
    let a = crate::app();
    std::thread::spawn(move || {
        for pk in &forget {
            crate::people::people_forget(pk.clone()); // 짝 맺을 때 사람으로도 등록했다(register_person) — 같이 지운다
        }
        let conns: Vec<Arc<Conn>> = CONNS.lock().unwrap().iter().filter(|c| forget.contains(&c.peer_pk)).cloned().collect(); // 잠금 밖에서 보낸다
        for c in conns {
            let _ = c.send(json!({ "t": "unpair" })); // 0.2.5+ 상대는 이쪽을 잊는다(옛 판·맥은 무시)
            c.close();
        }
        // 숫자 확인 중이던 그 기기 연결도 닫는다
        let pairing = PAIRING.lock().unwrap().take(); // 따로 꺼낸다 — if-let 안에서 다시 잠그면 멈춘다
        if let Some(p) = pairing {
            if forget.contains(&p.peer_pk) {
                p.close();
            } else {
                *PAIRING.lock().unwrap() = Some(p);
            }
        }
        if let Ok(s) = a.store("hera.json") {
            let _ = s.save();
        }
        apply();
        crate::log_to("control.log", "unpair: done");
    });
}

/// 파일을 맥으로 (블로킹 — spawn_blocking 에서). edge = 가장자리 포탈로 보냄 (맥 쪽 방향, 그 가장자리 위 0..1) → 맥이 그 자리에 물결
/// dev = 보낼 기기 (pk). 없으면 첫 기기
pub fn send_file_to(app: &AppHandle, path: &str, edge: Option<(String, f64)>, dev: Option<&str>) -> Result<(), String> {
    // 보내기 전 실패(연결 없음 · 파일 못 읽음)는 여기서 알린다 — 보낸 뒤의 거절·응답 없음은 Sent 이벤트가 알린다.
    // ponytail: 보내는 도중 끊김은 따로 알리지 않는다 (연결 상태 줄이 '끊김'으로 바뀜)
    let fail = |e: String| {
        let name = Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        crate::tray::toast(app, "fail", "보내지 못했어요", &format!("{name} · {e}"));
        e
    };
    let c = ready().into_iter().find(|c| dev.is_none_or(|d| d == c.peer_pk)).ok_or_else(|| fail("그 기기의 Hera와 연결되어 있지 않아요".into()))?;
    std::fs::File::open(path).map_err(|e| fail(e.to_string()))?;
    match edge {
        Some((side, pos)) => c.send_file_meta(Path::new(path), &sink(app), json!({ "via": "edge", "edge": side, "pos": pos })),
        None => c.send_file(Path::new(path), &sink(app)),
    }
}

/// 첫 이어진 기기 이름 (예전 '맥 연결됨' 자리)
pub fn files_connected() -> Option<String> {
    ready().first().map(|c| c.peer_name.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sub_edges_map_to_my_screen() {
        // 중심 PC 가 '네 왼쪽 0~50%' 라고 알려 줌 → 내 경계 상자(1920×1080) 왼쪽 위 절반
        let b = [0.0, 0.0, 1920.0, 1080.0];
        assert_eq!(sub_edge_rect(b, "left", (0.0, 50.0)), [0.0, 0.0, 0.0, 540.0]);
        assert_eq!(sub_edge_rect(b, "right", (25.0, 75.0)), [1920.0, 270.0, 0.0, 540.0]);
        assert_eq!(sub_edge_rect(b, "down", (0.0, 100.0)), [0.0, 1080.0, 1920.0, 0.0]);
    }
}
