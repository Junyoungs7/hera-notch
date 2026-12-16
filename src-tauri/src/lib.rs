// Hera for Windows: 트레이 + 노치 + 설정 창 + (필요할 때만) 화면 효과. 기능 목록·키·이벤트는 docs/spec.md.
// Windows 전용 모듈 — 맥 등에서는 stub.rs 의 같은 이름 모듈(빈 구현)로 컴파일만 된다 (docs/mac-port.md)
#[cfg(windows)]
mod drag;
#[cfg(windows)]
mod edge;
#[cfg(windows)]
mod launch;
#[cfg(windows)]
mod ripple;
#[cfg(windows)]
mod input; // Hera 입력 엔진 (마우스 · 키보드 넘기기 — Deskflow 대신)
#[cfg(windows)]
mod watch;
#[cfg(windows)]
mod mobile; // 폰 연결 (브라우저 · QR · 트랙패드 · 파일 · 글자 · 링크)
#[cfg(not(windows))]
mod stub;
#[cfg(not(windows))]
use stub::{drag, launch, watch};
mod control; // 로컬 제어 통로 (ARA 플러그인 등 — 127.0.0.1, 토큰)
mod crossing; // Hera Link 넘어감: 벽 · 자리 · 한 번만
mod link;
mod link_files;
mod link_near; // 주변 PC (비콘 pk·role·os · 초대) — 와이파이·블루투스처럼 고르기
mod link_layout;
mod notch; // 노치: 트리거 · 상태 기계 · 기하 (순수)
mod people; // 사람에게 파일 보내기 (같은 네트워크의 다른 Hera)
mod update; // 자동 업데이트 (HERA_UPDATE_URL 로 빌드했을 때)
mod tray; // 트레이 아이콘 · 알림(노치로)
mod ui;

use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, PhysicalSize, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};


/// 설정 저장소. ⚠ tauri_plugin_store 의 `store()` 는 부를 때마다 AppHandle 을 복제했다 버린다. AppHandle 안에는 tao 의 Rc(스레드 안전하지 않은 참조 수)가 있어,
/// 메인 스레드 밖에서 3초마다 복제하면 그 수가 어긋나 힙이 깨졌다 (0.3.x · 1.0.2 덤프 — 0xc0000374). 뿌리는 vendor/tao 의 Rc → Arc (Cargo.toml patch),
/// 여기서는 자주 도는 길의 복제를 없앤다: 이미 연 저장소는 복제 없이 빌려 온다
/// 메인 스레드에서 한 번 넣어 둔 AppHandle — 다른 스레드는 복제하지 말고 이걸 빌려 쓴다 (HeraStore 주석의 이유)
static APP_H: std::sync::OnceLock<AppHandle> = std::sync::OnceLock::new();
pub fn app() -> &'static AppHandle {
    APP_H.get().expect("setup 전")
}

pub trait HeraStore {
    fn store(&self, path: &str) -> tauri_plugin_store::Result<std::sync::Arc<tauri_plugin_store::Store<tauri::Wry>>>;
}
impl<M: Manager<tauri::Wry>> HeraStore for M {
    fn store(&self, path: &str) -> tauri_plugin_store::Result<std::sync::Arc<tauri_plugin_store::Store<tauri::Wry>>> {
        match tauri_plugin_store::StoreExt::get_store(self, path) {
            Some(s) => Ok(s),
            None => tauri_plugin_store::StoreExt::store(self, path), // 처음 한 번 (setup — 메인 스레드)
        }
    }
}
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// 바탕화면 오버레이(물결 · 끌기 받침 · 포탈 · 가장자리 띠 · 커서 찾기)가 켜져 있나.
/// 실행 인자: (없음) = 다 켬 · `--overlay` = 오버레이만 (ARA 플러그인) · `--headless` = 엔진만. hera.exe 를 그냥 다시 실행하면 다 켜진다
pub static UI: AtomicBool = AtomicBool::new(false);
/// Hera 자체 화면(노치 · 트레이 · 꾸미기)이 켜져 있나
pub static SHELL: AtomicBool = AtomicBool::new(false);

fn has_arg(a: &str) -> bool {
    std::env::args().any(|x| x == a)
}

/// `--sim`: 시험판 — 제어 통로 notch_sim/notch_state 를 받고, 링크 · 사람 · 업데이트 · 트레이를 켜지 않는다(숨은 데스크톱 시험이 사용자 작업 표시줄 · 네트워크에 안 닿게)
pub fn sim() -> bool {
    static S: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    // 디버그 빌드만 — 배포판에 --sim 을 붙여도 사용자 store · engine.json 에 시험 명령이 닿지 않게
    *S.get_or_init(|| cfg!(debug_assertions) && has_arg("--sim"))
}

/// `--managed=ara`: ARA 플러그인이 판을 관리한다 → 자체 업데이트 · 자동 시작 등록을 하지 않는다
pub fn managed() -> bool {
    static M: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *M.get_or_init(|| has_arg("--managed=ara"))
}

/// 지금 화면 모드 (제어 통로 status.mode)
pub fn mode() -> &'static str {
    if SHELL.load(Ordering::Relaxed) {
        "ui"
    } else if UI.load(Ordering::Relaxed) {
        "overlay"
    } else {
        "headless"
    }
}

const SETTINGS: (f64, f64) = (720.0, 600.0);

/// 테두리 없는 투명 창 (오버레이·효과 공통)
/// WebView2 인자 (모든 창이 같아야 한다 — 환경 하나를 같이 씀). 앞은 wry 기본값(이걸 주면 기본값이 빠지므로 다시 적음).
/// --renderer-process-limit=1: 노치 · 끌기 · 효과 · 설정 창이 렌더러 하나를 같이 씀(W5 측정: 창마다 렌더러 하나씩이면 쉬는 동안 +27MB).
const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --renderer-process-limit=1";

fn builder<'a>(app: &'a AppHandle, label: &'a str, url: String, (w, h): (f64, f64)) -> WebviewWindowBuilder<'a, tauri::Wry, AppHandle> {
    WebviewWindowBuilder::new(app, label, WebviewUrl::App(url.into()))
        .additional_browser_args(BROWSER_ARGS)
        .inner_size(w, h)
        .resizable(false)
        .decorations(false)
        .transparent(true)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible(false)
        .title("Hera")
}

/// 클릭 통과 오버레이 (watch 루프가 히트 rect 밖은 통과 · NOACTIVATE · TOOLWINDOW 를 유지)
pub(crate) fn overlay(app: &AppHandle, label: &'static str, query: &str, size: (f64, f64)) -> tauri::Result<WebviewWindow> {
    let surface = label.split('-').next().unwrap_or(label); // "fx-1" → surface=fx
    let win = builder(app, label, format!("index.html?surface={surface}{query}"), size)
        .shadow(false)
        .focusable(false)
        .build()?;
    let _ = ui::low_memory(&win); // 최적화일 뿐 — 실패해도 창은 쓴다
    let _ = ui::revive_on_crash(&win);
    watch::add_overlay(label, ui::hwnd(&win));
    Ok(win)
}

/// 보통 Windows 창 (제목 표시줄 · Alt+Tab · 작업 표시줄) — 설정. 처음 열 때 만들고 닫으면 파괴 (평소 메모리 0).
fn normal(app: &AppHandle, label: &str, url: String, title: &str, size: (f64, f64)) -> tauri::Result<WebviewWindow> {
    WebviewWindowBuilder::new(app, label, WebviewUrl::App(url.into()))
        .additional_browser_args(BROWSER_ARGS)
        .title(title)
        .inner_size(size.0, size.1)
        .min_inner_size(480.0, 360.0)
        .maximizable(false)
        .center()
        .visible(false)
        .disable_drag_drop_handler()
        .build()
        .inspect(|w| {
            let _ = ui::revive_on_crash(w);
        })
}

/// 설정 창: 있으면 그 섹션으로 + 앞으로. sec = general|link|deco|about (연결은 `link:devices` 처럼 탭까지)
pub(crate) fn open_settings(app: &AppHandle, sec: &str) -> tauri::Result<()> {
    if let Some(w) = app.get_webview_window("settings") {
        app.emit_to("settings", "settings-sec", sec)?;
        let _ = w.unminimize();
        w.show()?;
        return w.set_focus();
    }
    let win = normal(app, "settings", format!("index.html?surface=settings&sec={sec}"), "Hera 설정", SETTINGS)?;
    win.show()?;
    win.set_focus()
}

/// 모든 모니터, 주 모니터가 맨 앞
fn monitors_primary_first(app: &AppHandle) -> tauri::Result<Vec<tauri::Monitor>> {
    let prim = app.primary_monitor()?.map(|m| *m.position());
    let mut v = app.available_monitors()?;
    v.sort_by_key(|m| Some(*m.position()) != prim);
    Ok(v)
}

const FX_KINDS: [&str; 6] = ["snow", "rain", "leaves", "dawn", "sunset", "moon"];
static FX_GEN: AtomicU32 = AtomicU32::new(0);
// ponytail: 효과 창 라벨은 &'static (watch 오버레이 목록) — 모니터 4개까지, 더 필요하면 늘린다
const FX_LABELS: [&str; 4] = ["fx", "fx-1", "fx-2", "fx-3"];

/// 열려 있는 효과 창 전부
pub(crate) fn fx_windows(app: &AppHandle) -> Vec<WebviewWindow> {
    FX_LABELS.iter().filter_map(|l| app.get_webview_window(l)).collect()
}

/// 전체화면 효과 창: 투명·클릭 통과 오버레이를 그때만 만들고 25초 효과가 끝나면 JS 가 파괴. 전체화면 앱 중엔 안 만든다.
pub(crate) fn open_fx(app: &AppHandle, kind: &str) -> tauri::Result<()> {
    let Some(kind) = FX_KINDS.iter().find(|k| **k == kind) else { return Ok(()) };
    if watch::FULLSCREEN.load(Ordering::Relaxed) || !fx_windows(app).is_empty() {
        return Ok(());
    }
    for (m, label) in monitors_primary_first(app)?.iter().zip(FX_LABELS) {
        let (pos, size, s) = (*m.position(), *m.size(), m.scale_factor());
        // 높이 -1px: 모니터를 꽉 채운 최상위 창은 셸이 '전체화면 앱'으로 판정한다(QUNS_BUSY)
        let size = PhysicalSize::new(size.width, size.height.saturating_sub(1));
        let win = overlay(app, label, &format!("&fx={kind}"), (size.width as f64 / s, size.height as f64 / s))?;
        win.on_window_event(move |e| {
            if let WindowEvent::Destroyed = e {
                watch::remove_overlay(label);
            }
        });
        let r = win.set_position(pos).and_then(|_| win.set_size(size)).and_then(|_| win.show());
        if r.is_err() {
            let _ = win.destroy();
            return r;
        }
    }
    // 안전망: 웹뷰가 멈춰 onDone 이 안 와도 40초 뒤 파괴 (그 사이 새 효과가 열렸으면 그대로)
    let (h, gen) = (crate::app(), FX_GEN.fetch_add(1, Ordering::Relaxed) + 1);
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(40));
        if FX_GEN.load(Ordering::Relaxed) == gen {
            fx_windows(&h).into_iter().for_each(|w| drop(w.destroy()));
        }
    });
    Ok(())
}

/// store 변경 구독 (Rust). ⚠ tauri-plugin-store 는 store 잠금을 쥔 채 'store://change' 를 emit 하고, Rust 리스너는 그 emit 안에서
/// 바로 불린다 → 리스너가 store 를 다시 만지면 교착. 그래서 전용 스레드로 넘겨 순서대로 처리한다.
pub(crate) fn listen_store(app: &AppHandle, f: impl Fn(&str, Option<serde_json::Value>) + Send + 'static) {
    use tauri::Listener;
    let (tx, rx) = std::sync::mpsc::channel::<(String, Option<serde_json::Value>)>();
    std::thread::spawn(move || {
        for (k, v) in rx {
            f(&k, v);
        }
    });
    app.listen_any("store://change", move |e| {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(e.payload()) {
            if let Some(k) = v["key"].as_str() {
                let _ = tx.send((k.to_string(), (v["exists"] == true).then(|| v["value"].clone())));
            }
        }
    });
}

/// store 의 켜고 끄는 값 (없으면 dflt)
pub(crate) fn flag(app: &AppHandle, key: &str, dflt: bool) -> bool {
    app.store("hera.json").ok().and_then(|s| s.get(key)).and_then(|v| v.as_bool()).unwrap_or(dflt)
}

/* ── 선반: store `shelf:<id>` = { id, path, at, from } (from = "pc" | "mac"). 넣기는 모두 여기로 (넘치면 오래된 것부터 뺀다) ── */
pub const SHELF_MAX: usize = 8;

/// 새 선반 목록: 같은 경로는 앞으로 옮기고, 넘치면 오래된 것(at 작은 것)부터 뺀다 → (넣을 항목, 지울 키)
pub fn shelf_plan(cur: &[(String, serde_json::Value)], paths: &[String], from: &str, now: i64) -> (Vec<(String, serde_json::Value)>, Vec<String>) {
    let mut del: Vec<String> = cur.iter().filter(|(_, v)| paths.iter().any(|p| v["path"].as_str() == Some(p))).map(|(k, _)| k.clone()).collect();
    let mut keep: Vec<&(String, serde_json::Value)> = cur.iter().filter(|(k, _)| !del.contains(k)).collect();
    keep.sort_by_key(|(_, v)| v["at"].as_i64().unwrap_or(0));
    let over = (keep.len() + paths.len()).saturating_sub(SHELF_MAX);
    del.extend(keep.iter().take(over).map(|(k, _)| k.clone()));
    let add = paths
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let id = format!("{:x}{i}", now);
            (format!("shelf:{id}"), serde_json::json!({ "id": id, "path": p, "at": now + i as i64, "from": from }))
        })
        .collect();
    (add, del)
}

/// 최근 받은 파일 (기기 · 사람, 이번 실행 동안 20개) — 제어 통로 recent_files
static RECENT: std::sync::Mutex<Vec<serde_json::Value>> = std::sync::Mutex::new(Vec::new());

pub(crate) fn recent_files() -> Vec<serde_json::Value> {
    RECENT.lock().unwrap().clone()
}

pub(crate) fn shelve(app: &AppHandle, paths: &[String], from: &str) {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
    if from != "pc" {
        let mut r = RECENT.lock().unwrap();
        for p in paths {
            let name = std::path::Path::new(p).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            r.insert(0, serde_json::json!({ "path": p, "name": name, "from": from, "at": now }));
        }
        r.truncate(20);
    }
    let Ok(s) = app.store("hera.json") else { return };
    let cur: Vec<(String, serde_json::Value)> = s.entries().into_iter().filter(|(k, _)| k.starts_with("shelf:")).collect();
    let (add, del) = shelf_plan(&cur, paths, from, now);
    for k in del {
        s.delete(k);
    }
    for (k, v) in add {
        s.set(k, v);
    }
}

/// 글 카드 (0.3.0 — 사람이 보낸 글·코드 조각): { id, kind:"text", text, at, from } — path 가 없다. 클립보드에는 쓰지 않는다(받는 쪽이 [복사])
pub(crate) fn shelve_text(app: &AppHandle, text: &str, from: &str) {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
    let Ok(s) = app.store("hera.json") else { return };
    let cur: Vec<(String, serde_json::Value)> = s.entries().into_iter().filter(|(k, _)| k.starts_with("shelf:")).collect();
    // 빈 경로 한 자리로 넘침 계산만 빌린다(같은 경로 합치기는 path 가 있는 파일끼리만 — 글 카드는 안 걸린다)
    let (add, del) = shelf_plan(&cur, &[String::new()], from, now);
    for k in del {
        s.delete(k);
    }
    for (k, mut v) in add {
        if let Some(o) = v.as_object_mut() {
            o.remove("path");
            o.insert("kind".into(), "text".into());
            o.insert("text".into(), text.into());
        }
        s.set(k, v);
    }
    let _ = s.save();
}

#[tauri::command]
fn shelf_add(app: AppHandle, paths: Vec<String>) {
    shelve(&app, &paths, "pc");
}

/// 선반 '열기' · 설정 폴더 열기 (기본 앱으로)
#[tauri::command]
async fn open_path(path: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || launch::sta(move || launch::launch(&path))).await.map_err(|e| e.to_string())?
}

/// 선반 '더 보기': 받은 파일이 쌓이는 폴더 (다운로드\Hera — 맥 · 사람에게서 받은 파일) 를 탐색기로. 없으면 만든다
#[tauri::command]
async fn shelf_folder(app: AppHandle) -> Result<(), String> {
    let dir = link::recv_dir(&app);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    open_path(dir.display().to_string()).await
}

/// 설정 '지금 한 번 보기'
#[tauri::command]
async fn fx(app: AppHandle, kind: String) -> Result<(), String> {
    open_fx(&app, &kind).map_err(|e| e.to_string())
}

/* ── Hera Link (link.rs 연결 · input.rs 입력 엔진 · link_files.rs 암호 채널) ── */
// 연결 명령은 (async) = 화면 스레드 밖에서 — 연결 잠금을 기다리는 동안 화면이 얼지 않게
#[tauri::command(async)]
fn link_status() -> (link::Status, Option<String>) {
    (link::status(), link::files_connected())
}

/// 설정을 바꾼 뒤: 상태 · 가장자리 · 입력 배치를 다시 (켜졌으면 연결 채널도 시작)
#[tauri::command(async)]
fn link_apply() {
    link::apply();
}

/// 배치 캔버스: 모든 모니터(PC·맥) + 변환된 엔진 링크 구간 + 표현 못 하는 배치 설명
#[tauri::command(async)]
fn link_plan(app: AppHandle) -> (Vec<link_layout::Mon>, link_layout::Plan) {
    link::plan(&app)
}

#[tauri::command(async)]
fn link_pair(ok: bool) {
    link::pair_confirm(ok);
}

/// 기기 빼기 (id 없으면 모두)
#[tauri::command(async)]
fn link_unpair(app: AppHandle, id: Option<String>) {
    link::unpair(&app, id);
}

/// 이어질 기기 목록 + 지금 이어졌나 (설정 · 노치)
#[tauri::command(async)]
fn link_devices(app: AppHandle) -> Vec<serde_json::Value> {
    devices_json(&app)
}

/// link_devices 의 몸통 — 다른 스레드(제어 통로)는 AppHandle 을 복제하지 않고 이걸 부른다
pub fn devices_json(app: &AppHandle) -> Vec<serde_json::Value> {
    let on = link::connected(&app);
    let role = link::read_cfg(&app).1.role;
    let held = link::held(&app); // 연결 해제한 기기 (0.2.7)
    let mut list: Vec<serde_json::Value> = link::devices(&app)
        .iter()
        .map(|d| {
            serde_json::json!({ "id": d.id, "name": d.name, "os": d.os, "files": on.iter().any(|x| x.0 == d.id), "paired": d.id != "mac", "held": held.contains(&d.id) })
        })
        .collect();
    // 서브: 짝 맺은 메인도 보낼 곳이다(흔들기 받침 · 포탈 · 보내기) — 메인은 기기 목록이 아니라 link.serverPk 로만 기억한다 (0.2.3)
    if role == "sub" {
        let s = app.store("hera.json").ok();
        let get = |k: &str| s.as_ref().and_then(|s| s.get(k)).and_then(|v| v.as_str().map(String::from));
        if let Some(pk) = get("link.serverPk").filter(|pk| !list.iter().any(|d| d["id"] == pk.as_str())) {
            let conn = on.iter().find(|x| x.0 == pk);
            let name = get("link.serverName").or_else(|| conn.map(|x| x.1.clone())).unwrap_or_else(|| "메인 PC".into());
            // 메인은 윈도우뿐(맥 Hera 는 서브만) — connected() 의 os 는 기기 목록에 없으면 "mac" 으로 짐작하므로 쓰지 않는다
            list.push(serde_json::json!({ "id": pk, "name": name, "os": "win", "files": conn.is_some(), "paired": true, "role": "main", "held": held.contains(&pk) }));
        }
    }
    list
}

/// edge·pos = 가장자리 포탈로 보냄 (맥이 그 자리에 물결)
#[tauri::command]
async fn link_send(app: AppHandle, path: String, edge: Option<String>, pos: Option<f64>, dev: Option<String>) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || link::send_file_to(&app, &path, edge.zip(pos), dev.as_deref())).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn settings_open(app: AppHandle, sec: String) -> Result<(), String> {
    open_settings(&app, &sec).map_err(|e| e.to_string())
}

/// 자기 창 닫기 (설정 · 효과)
#[tauri::command]
fn close_self(window: WebviewWindow) -> Result<(), String> {
    window.destroy().map_err(|e| e.to_string())
}

/// Windows 시작 시 실행: on = None 이면 읽기만
#[tauri::command]
fn autostart(app: AppHandle, on: Option<bool>) -> bool {
    let a = app.autolaunch();
    if let Some(on) = on.filter(|_| !managed()) {
        // ARA 플러그인 판은 등록하지 않는다 (플러그인 폴더 경로가 Run 에 남지 않게 — 켜기는 ARA 몫)
        let _ = if on { a.enable() } else { a.disable() };
    }
    a.is_enabled().unwrap_or(false)
}

/// 노치 설정 칸의 모니터 그림: (이름, [x, y, w, h] 물리 px, 배율, 주 모니터)
#[tauri::command]
fn notch_monitors() -> Vec<(String, [f64; 4], f64, bool)> {
    watch::monitors()
}

/// 노치 판 모양(물리 px [x, y, w, h, 반경] 목록) → 창 영역. 움직이는 동안 매 프레임
#[tauri::command]
fn notch_shape(window: WebviewWindow, parts: Vec<[f64; 5]>) {
    watch::notch_region(ui::hwnd(&window), &parts);
}

/// 허락 알림 켬? (헤라 설정 notch.askAlerts, 없으면 켬 — ARA 에는 끄개를 두지 않음)
pub fn ask_alerts(app: &AppHandle) -> bool {
    app.store("hera.json").ok().and_then(|s| s.get("notch.askAlerts")).and_then(|v| v.as_bool()).unwrap_or(true)
}

/// 노치가 허락 알림을 보이는가 = 노치 창이 있음(화면 있는 헤라) + 설정 켬
pub fn notch_shows_asks(app: &AppHandle) -> bool {
    SHELL.load(Ordering::Relaxed) && ask_alerts(app)
}

/// mobile_ai 를 노치에도: ask = 허락 알림(답할 때까지) · ask-gone = 뺌. 글은 폰과 같은 규칙으로 다듬은 것(mobile::ai_item)
#[cfg(windows)]
pub fn notch_ask(app: &AppHandle, r: &serde_json::Value) {
    let Ok(v) = mobile::ai_item(r, 0) else { return };
    let id = v["id"].as_str().unwrap_or("");
    match v["kind"].as_str() {
        Some("ask") if notch_shows_asks(app) => watch::notch_alert("ask", v["text"].as_str().unwrap_or(""), v["tab"].as_str().unwrap_or(""), id, v["danger"] == true),
        Some("ask-gone") => watch::notch_alert_drop("ask", id),
        _ => {}
    }
}

/// 노치 알림 목록 (창이 처음 뜰 때)
#[tauri::command]
fn notch_alerts() -> serde_json::Value {
    watch::notch_alerts()
}

/// 노치 알림에 답 · 닫기: 허락 → mobile-ask 이벤트(ARA 가 받음), 짝 확인 → 그 숫자 확인, 나머지는 그냥 뺌
#[tauri::command(async)]
fn notch_answer(seq: u64, allow: bool) -> Result<(), String> {
    let app = app();
    let Some((kind, key)) = watch::notch_alert_take(seq) else { return Ok(()) };
    match kind.as_str() {
        #[cfg(windows)]
        "ask" => mobile::answer_pc(&app, &key, allow),
        "pair" if key == "people" => {
            people::people_confirm(allow);
            Ok(())
        }
        "pair" => {
            link::pair_confirm(allow);
            Ok(())
        }
        _ => {
            let _ = app;
            Ok(())
        }
    }
}

/// 노치 기기 키: 이어질 PC(link_devices) + 폰(폰 연결이 켜져 있으면). on = 지금 이어짐
#[tauri::command(async)]
fn notch_devices(app: AppHandle) -> Vec<serde_json::Value> {
    #[allow(unused_mut)]
    let mut v: Vec<serde_json::Value> = devices_json(&app)
        .into_iter()
        .map(|d| serde_json::json!({ "id": d["id"], "name": d["name"], "kind": if d["os"] == "mac" { "mac" } else { "pc" }, "on": d["files"] == true }))
        .collect();
    #[cfg(windows)]
    {
        let m = mobile::info(&app);
        if m["on"] == true {
            for p in m["phones"].as_array().into_iter().flatten() {
                v.push(serde_json::json!({ "id": p["id"], "name": p["name"], "kind": "phone", "on": p["live"] == true }));
            }
        }
    }
    v
}

/// 노치 기기 키 누름: 이어져 있으면 연결 해제, 아니면 [연결] (제어 통로 disconnect · link_connect 와 같음)
#[tauri::command(async)]
fn notch_dev(app: AppHandle, id: String, on: bool) -> Result<(), String> {
    if on {
        link::connect_to(&app, Some(&id), None)
    } else {
        link::disconnect(&app, &id);
        Ok(())
    }
}

/// 노치 닫기 (Esc · 다른 창을 누름) — 단축키로 열었으면 앞 창으로 되돌림
#[tauri::command]
fn notch_close() {
    watch::NOTCH_CLOSE.store(true, Ordering::Relaxed);
}

#[tauri::command]
fn report_hit_rects(window: WebviewWindow, rects: Vec<[f64; 4]>) {
    watch::set_rects(window.label(), rects);
}

/// 지금은 읽지 않는 예전 키 (캡슐 · 허브 · 할 일 · 달력 · 채팅 · Team · 터미널 · MCP · OCR · 상용구 · LP · 최근 복사 · 상단 공간). 시작 때 한 번 지운다.
const OLD_KEYS: [&str; 22] = [
    "alarm.", "appbar.", "chat", "dock.", "event:", "float.", "group:", "island.", "lp.", "mcp.", "record:", "seeded", "snippet", "sync.", "team", "term.", "todo", "tomb:",
    "turntable.", "note.edit", "notes.shown", "fx.enabled",
];

pub fn old_key(k: &str) -> bool {
    OLD_KEYS.iter().any(|p| k.starts_with(p))
}

/// 꺼짐 기록: release 는 panic = "abort" 라 어느 스레드든 panic 하나면 앱이 말없이 꺼진다 → 꺼지기 전에 이유를 남긴다.
/// %APPDATA%\dev.hera.dock\crash.log (64KB 넘으면 새로)
fn crash_log(line: &str) {
    log_to("crash.log", line);
}

/// %APPDATA%\dev.hera.dock\<file> 에 한 줄 (64KB 넘으면 새로) — crash.log · drag.log
pub(crate) fn log_to(file: &str, line: &str) {
    // 시험판(--sim)은 사용자 자료 폴더에 쓰지 않는다
    let sub = if sim() { "dev.hera.notchsim" } else { "dev.hera.dock" };
    let Some(dir) = std::env::var_os("APPDATA").map(|a| std::path::PathBuf::from(a).join(sub)) else { return };
    let p = dir.join(file);
    let _ = std::fs::create_dir_all(&dir);
    if std::fs::metadata(&p).is_ok_and(|m| m.len() > 64 * 1024) {
        let _ = std::fs::remove_file(&p);
    }
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) {
        use std::io::Write;
        let _ = writeln!(f, "[{t}] {line}");
    }
}

/// pid 가 ms 안에 끝나지 않고 아직 살아 있으면 true (0 = 지금 살아 있나만). 못 열면(없음 · 권한) false
#[cfg(windows)]
pub fn wait_pid(pid: u32, ms: u32) -> bool {
    use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_ACCESS_RIGHTS};
    let Ok(h) = (unsafe { OpenProcess(PROCESS_ACCESS_RIGHTS(0x0010_0000), false, pid) }) else { return false }; // SYNCHRONIZE
    let alive = unsafe { WaitForSingleObject(h, ms) } == windows::Win32::Foundation::WAIT_TIMEOUT;
    let _ = unsafe { windows::Win32::Foundation::CloseHandle(h) };
    alive
}

/// 끝내는 중(트레이 · 제어 통로 quit · 업데이트 설치) — 이때 난 panic 으로는 다시 띄우지 않는다
pub static QUITTING: AtomicBool = AtomicBool::new(false);

/// 배포판은 panic = "abort" 라 어느 스레드든 panic 하나면 앱(노치)이 말없이 사라진다 → 꺼지기 직전에 한 번 다시 띄운다.
/// 1분에 한 번까지(restart.stamp) — 켜자마자 또 죽는 고장이면 거기서 멈춘다. 새 프로세스는 이 프로세스가 끝나 단일 실행 잠금이
/// 풀리도록 잠깐 기다렸다 뜬다(--after-crash). 디버그 · 시험판 · ARA 가 관리하는 엔진(ARA 가 다시 띄움)은 안 함
#[cfg(windows)]
fn relaunch_after_crash() {
    static ONCE: AtomicBool = AtomicBool::new(false); // 두 스레드가 같이 panic 해도 한 번만
    if cfg!(debug_assertions) || managed() || QUITTING.load(Ordering::Relaxed) || ONCE.swap(true, Ordering::Relaxed) {
        return;
    }
    let Some(dir) = std::env::var_os("APPDATA").map(|a| std::path::PathBuf::from(a).join("dev.hera.dock")) else { return };
    let stamp = dir.join("restart.stamp");
    if std::fs::metadata(&stamp).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e.as_secs() < 60)) {
        crash_log("relaunch: skipped (crashed again within 60s)");
        return;
    }
    let _ = std::fs::write(&stamp, b"");
    let Ok(exe) = std::env::current_exe() else { return };
    let args: Vec<String> = std::env::args().skip(1).filter(|a| !a.starts_with("--after-crash")).chain([format!("--after-crash={}", std::process::id())]).collect();
    use std::os::windows::process::CommandExt;
    let ok = std::process::Command::new(exe).args(&args).creation_flags(0x0800_0000 | 0x0000_0008).spawn().is_ok(); // NO_WINDOW · DETACHED
    crash_log(&format!("relaunch: {}", if ok { "started" } else { "failed" }));
}

pub fn run() {
    // 죽은 앞 프로세스가 끝나 단일 실행 잠금을 놓을 때까지 (덤프 쓰기로 몇 초 걸릴 수 있음 — 10초까지)
    #[cfg(windows)]
    if let Some(pid) = std::env::args().find_map(|a| a.strip_prefix("--after-crash=").and_then(|p| p.parse::<u32>().ok())) {
        wait_pid(pid, 10_000);
    }
    #[cfg(windows)]
    control::take_over_ara(); // E3 — 단일 실행 잠금(아래 플러그인) 전에
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let th = std::thread::current().name().unwrap_or("?").to_string();
        crash_log(&format!("panic in thread '{th}': {info}"));
        #[cfg(windows)]
        relaunch_after_crash();
        prev(info);
    }));
    tauri::Builder::default()
        // 창 라이브러리(tao)가 키보드 raw input 을 등록하면, 헤라 창(설정)이 앞에 있을 때 키보드 훅이 불리지 않아 서브 PC 로 키가 안 갔다 → 등록하지 않는다 (wry #1761)
        .device_event_filter(tauri::DeviceEventFilter::Always)
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            if args.iter().any(|a| a == "--headless") {
                return; // 엔진은 이미 돈다
            }
            if args.iter().any(|a| a == "--overlay") {
                start_later(app, false); // 헤드리스로 돌던 엔진에 오버레이만
            } else if SHELL.load(Ordering::Relaxed) {
                watch::NOTCH_KEY.store(true, Ordering::Relaxed); // 두 번째 실행 = 노치
            } else {
                start_later(app, true); // 헤드리스 · 오버레이로 돌던 엔진에 화면을 다 켠다
            }
        }))
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, None))
        .plugin(tauri_plugin_store::Builder::new().build())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            settings_open, close_self, autostart, report_hit_rects, notch_monitors, notch_shape, notch_close, notch_alerts, notch_answer, notch_devices, notch_dev, shelf_add, shelf_folder, open_path, fx,
            link_status, link_apply, link_pair, link_unpair, link_devices, link_send, link_plan,
            drag::drag_file, drag::drag_hide, drag::portal_drop_here, update::update_check,
            people::people_pair, people::people_pair_ip, people::people_my_ip, people::people_confirm, people::people_near, people::people_pairing, people::people_forget, people::people_send,
        ])
        .setup(|app| {
            // 깨진 hera.json: 스토어 플러그인은 읽기 오류를 무시하고 빈 스토어로 열어 곧 덮어쓴다 → 먼저 옆으로 치워 둔다
            let file = app.path().app_data_dir()?.join("hera.json");
            if std::fs::read(&file).is_ok_and(|b| serde_json::from_slice::<serde_json::Map<String, serde_json::Value>>(&b).is_err()) {
                let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
                let bak = file.with_file_name(format!("hera.json.bak-{ts}"));
                eprintln!("hera.json 이 깨져 있어 {}로 옮기고 새로 만든다: {:?}", bak.display(), std::fs::rename(&file, &bak));
            }
            let _ = APP_H.set(app.handle().clone()); // setup = 메인 스레드
            let s = app.store("hera.json")?;
            for (k, _) in s.entries() {
                if old_key(&k) {
                    s.delete(k);
                }
            }
            let h = app.handle();
            // %APPDATA%\dev.hera.dock\link (0.1 의 Deskflow 사본 · 인증서)는 건드리지 않는다 — 설치판 0.1 과 ARA 플러그인 0.2 를 오가도 0.1 의 짝이 남게
            // 엔진 (화면 없이도): 연결 · 입력 · 클립보드 · 파일 · 사람 · 자동 업데이트 · 제어 통로
            // 시험판은 --sim-link 일 때만 연결을 켠다 (127.0.0.1 만 · 비콘 없음 — link_sleep_check.py)
            if !sim() || has_arg("--sim-link") {
                link::start(h);
                link::files_start(h);
            }
            if !sim() {
                people::start(h); // 사람에게 보내기 (켜져 있으면)
            }
            if !managed() && !sim() {
                update::start(h); // 자동 업데이트 (ARA 플러그인 판은 ARA 가 올린다)
                // 1.0: 예전엔 ARA 가 엔진을 켜 줬다 → 혼자 도는 앱은 처음 한 번 로그인 시 켜기를 등록한다(설정 › 일반에서 끔 · 끈 건 다시 켜지 않음)
                if !cfg!(debug_assertions) {
                    if let Ok(s) = h.store("hera.json") {
                        if s.get("autostart.set").is_none() {
                            let _ = h.autolaunch().enable();
                            s.set("autostart.set", true);
                        }
                    }
                }
            }
            control::start(h);
            let a = crate::app();
            listen_store(h, move |k, _| {
                if matches!(k, "deco.enabled" | "locator.enabled" | "notch.monitor" | "notch.dwell" | "notch.place") {
                    watch::RECHECK.store(true, Ordering::Relaxed); // 2초 기다리지 않고 바로 적용
                }
                if matches!(k, "link.cross" | "link.tap") {
                    link::apply(); // 넘어가기 · 두 번 톡톡 스위치 → 입력 배치를 바로 다시
                }
                if k == "notch.askAlerts" && !ask_alerts(&a) {
                    watch::notch_alert_drop_kind("ask"); // 끄면 떠 있던 허락 알림도 뺌(폰 쪽은 그대로)
                }
                if k == "people.enabled" && !sim() {
                    people::start(&a); // 꺼져 있다 켜면 시작 (끄면 비콘만 멈춘다)
                }
                if k.starts_with("shelf:") {
                    let _ = a.emit("shelf", ()); // 제어 통로 이벤트 (선반이 바뀜)
                }
            });
            // 0.2.4: 화면(웹뷰) 만들기가 멈추면 이벤트 루프가 돌지 않는다 — 어디까지 갔는지 control.log 에
            log_to("control.log", "setup: windows…");
            if has_arg("--overlay") {
                start_overlay(h)?;
            } else if !has_arg("--headless") {
                start_ui(h)?;
            }
            log_to("control.log", "setup: done");
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building hera")
        .run(|_, e| {
            if let tauri::RunEvent::Ready = e {
                log_to("control.log", "event loop: ready");
            }
            // 창이 모두 닫혀도 트레이 앱은 계속 (끝내기 = 트레이 메뉴 '끝내기' → exit(0) 만)
            if matches!(e, tauri::RunEvent::Exit | tauri::RunEvent::ExitRequested { code: Some(_), .. }) {
                QUITTING.store(true, Ordering::Relaxed); // 로그오프 · exit(n) — 끝나는 길의 panic 으로 다시 띄우지 않음
            }
            if let tauri::RunEvent::ExitRequested { code: None, api, .. } = e {
                crash_log("exit requested with no windows left — kept running");
                api.prevent_exit();
            }
        });
}

/// 화면을 메인 스레드에서 켠다 (헤드리스로 돌던 엔진 · 제어 통로 show_ui / overlay). all = 노치 · 트레이까지
pub(crate) fn start_later(app: &AppHandle, all: bool) {
    let h = crate::app();
    let _ = app.run_on_main_thread(move || {
        if let Err(e) = if all { start_ui(&h) } else { start_overlay(&h) } {
            crash_log(&format!("start_ui: {e}"));
        }
    });
}

/// 바탕화면 오버레이: 끌기 오버레이(받침 · 포탈) · watch 루프(물결 · 커서 찾기 · 끌기) · 가장자리 띠 (한 번만)
fn start_overlay(app: &AppHandle) -> tauri::Result<()> {
    if UI.swap(true, Ordering::Relaxed) {
        return Ok(());
    }
    // 끌기 오버레이 (받침 · 포탈): 숨겨 두고 파일을 끌 때만 그 모니터를 덮는다 (drag.rs)
    let d = overlay(app, "drag", "", (800.0, 600.0))?;
    drag::set_hwnd(ui::hwnd(&d));
    // 파일 끌기 확정은 Rust 에서 바로 (0.2.3): 전엔 JS 가 DragEnter 를 받아 drag_file 을 되부를 때까지 기다렸다 —
    // 며칠 숨어 있던 웹뷰(메모리 낮춤)는 그 왕복이 시험 시간(PROBE_MS)을 넘길 수 있다
    d.on_window_event(|e| {
        if let WindowEvent::DragDrop(tauri::DragDropEvent::Enter { paths, .. }) = e {
            if !paths.is_empty() {
                drag::drag_file();
            }
        }
    });
    watch::start();
    link::apply(); // 가장자리 띠
    Ok(())
}

/// 화면 전부: 오버레이 + 노치 · 트레이 (한 번만)
fn start_ui(app: &AppHandle) -> tauri::Result<()> {
    start_overlay(app)?;
    if SHELL.swap(true, Ordering::Relaxed) {
        return Ok(());
    }
    let h = app;
    // 노치: 고른 모니터 위 가운데에 투명 창 하나를 늘 둔다 — 닫혀 있으면 히트 rect 0개라 클릭은 전부 아래로 (watch 루프가 자리 · 열기 · 닫기)
    let nw = overlay(app, "notch", if sim() { "&sim=1" } else { "" }, notch::WIN)?;
    // 판 모양 밖은 아무것도 안 그림(빈 영역에서 시작). 판은 연기 유리 — 흐림 없는 반투명 막(88%)을 CSS 가 그리고
    // 투명 웹뷰라 뒤가 살짝 비친다. OS 흐림(Acrylic · accent)은 안 씀: 포커스 없는 창에선 단색으로 떨어짐(사용자 실기)
    watch::notch_region(ui::hwnd(&nw), &[]);
    if !sim() {
        watch::notch_hotkey_start();
    }
    link::apply(); // 상태 아이콘
    if sim() {
        return Ok(()); // 시험판은 트레이 아이콘을 만들지 않는다 (사용자 작업 표시줄에 뜨므로)
    }

    let menu = Menu::with_items(h, &[&MenuItem::with_id(app, "settings", "설정", true, None::<&str>)?, &MenuItem::with_id(app, "quit", "종료", true, None::<&str>)?])?;
    TrayIconBuilder::with_id("main")
        .icon(app.default_window_icon().cloned().unwrap())
        .tooltip("Hera")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|_, e| {
            // 왼쪽 클릭 = 노치 열기 (단축키와 같은 길)
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                watch::NOTCH_KEY.store(true, Ordering::Relaxed);
            }
        })
        .on_menu_event(|app, e| match e.id().as_ref() {
            "settings" => {
                let _ = open_settings(app, "general");
            }
            "quit" => {
                QUITTING.store(true, Ordering::Relaxed);
                // 디바운스(100ms) 대기 중인 쓰기를 즉시 저장
                if let Ok(s) = app.store("hera.json") {
                    let _ = s.save();
                }
                app.exit(0)
            }
            _ => {}
        })
        .build(h)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// (a13) 권한 목록(capability)에 없는 창은 store·이벤트 호출이 모두 거절된다 — Rust 가 만드는 창 라벨은 모두 들어 있어야 한다.
    #[test]
    fn every_window_label_has_the_capability() {
        let cap: serde_json::Value = serde_json::from_str(include_str!("../capabilities/default.json")).unwrap();
        let pats: Vec<&str> = cap["windows"].as_array().unwrap().iter().filter_map(|v| v.as_str()).collect();
        let covered = |l: &str| pats.iter().any(|p| p.strip_suffix('*').map_or(*p == l, |pre| l.starts_with(pre)));
        let mut labels = vec!["settings".to_string(), "drag".into(), "notch".into()];
        labels.extend(FX_LABELS.iter().map(|s| s.to_string()));
        for l in labels {
            assert!(covered(&l), "권한 목록에 창 {l} 없음 → store·이벤트 호출이 거절된다");
        }
    }

    #[test]
    fn old_keys_go_new_keys_stay() {
        for k in ["record:calc", "todo:1", "event:x", "chat.unread", "chatin:f", "team.group:g", "term.hotkey", "mcp.enabled", "island.pos", "float.notes", "appbar.on", "lp.star", "alarm.fired", "sync.meta", "fx.enabled", "dock.pinned", "seeded", "snippet:a", "note.edit"] {
            assert!(old_key(k), "{k} 는 지워야 한다");
        }
        for k in ["note:1", "note.color", "notes.board", "shelf:a", "link.cfg", "link.share", "locator.enabled", "ripple.enabled", "deco.enabled", "fx.city", "fx.coords", "fx.weather", "ascii.idleMin", "pet.kind", "board.rect"] {
            assert!(!old_key(k), "{k} 는 남아야 한다");
        }
    }

    #[test]
    fn shelf_rules() {
        let cur = |n: usize| (0..n).map(|i| (format!("shelf:{i}"), json!({ "id": i.to_string(), "path": format!("C:\\f{i}"), "at": i as i64 }))).collect::<Vec<_>>();
        // 같은 경로는 앞으로 (중복 없음)
        let (add, del) = shelf_plan(&cur(3), &["C:\\f1".into()], "pc", 100);
        assert_eq!(del, ["shelf:1"]);
        assert_eq!((add.len(), add[0].1["path"].as_str(), add[0].1["from"].as_str()), (1, Some("C:\\f1"), Some("pc")));
        // 넘치면 오래된 것부터
        let (add, del) = shelf_plan(&cur(SHELF_MAX), &["C:\\new".into(), "C:\\new2".into()], "mac", 100);
        assert_eq!(del, ["shelf:0", "shelf:1"]);
        assert_eq!(add.iter().map(|a| a.1["at"].as_i64().unwrap()).collect::<Vec<_>>(), [100, 101]);
        assert!(add.iter().all(|a| a.1["from"] == "mac"));
        assert_eq!(shelf_plan(&[], &[], "pc", 1), (vec![], vec![]));
    }
}
