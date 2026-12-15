// 폰 연결(엔진 0.3.0 · ara-pc 0.4.0) — 계획 OFA agent_talk/hera-mobile-plan.md, 시안 mockups/ara-hera-mobile-v1 A안.
// 폰에는 앱 없이 브라우저만: [폰 연결]을 켜면 같은 LAN 에 작은 웹페이지(mobile.html)를 띄우고, QR(주소·포트·일회용 토큰)로 연다.
// 넘어감(link·crossing)·입력 훅과 섞지 않는다 — 입력은 input::inject(m·b·w·leave) · text · tap 만 부른다.
// HTTP 는 라우트 몇 개뿐이라 std 로 직접(연결마다 한 요청, Connection: close). WebSocket 은 트랙패드 입력(폰 → PC 한 방향)만.
// 보안: 사설 IP 만 · Host/Origin 확인 · 일회용 토큰(5분, 한 번, POST 로만 씀) → 세션 쿠키(HttpOnly, SameSite=Strict, 하루 미끄럼, store 엔 해시만, 맺은 IP 에 묶음) ·
//       사설 IP 만(서브넷은 안 봄 — 유선 PC·다른 대역 와이파이) · 쓰기·WS 는 Origin 필수 · 연결 32개·IP 당 6 · 요청 머리 8KB·10초 ·
//       인증 실패 1분 10회면 그 IP 10분 차단 · WS 초당 240 · 업로드 2GB · 다운로드는 선반 id 로만 · 30분 아무도 안 쓰면 꺼짐.
use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use base64::Engine;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter};
use tauri_plugin_store::StoreExt;

pub const PORT: u16 = 24820;
const TOKEN_TTL: Duration = Duration::from_secs(5 * 60);
const SESSION_MS: i64 = 24 * 3600 * 1000; // 하루 — /hello 마다 쿠키를 다시 줘서 매일 쓰면 안 끊긴다
const MAX_PHONES: usize = 3;
const IDLE_OFF: Duration = Duration::from_secs(30 * 60);
const UPLOAD_MAX: u64 = 2 << 30;
const SPARE: u64 = 1 << 30; // 업로드 뒤에도 남아야 할 디스크
const FAIL_MAX: u32 = 10;
const FAIL_WIN: Duration = Duration::from_secs(60);
const BLOCK: Duration = Duration::from_secs(600);
const WS_RATE: u32 = 240;
const WS_MAX: usize = 16 * 1024; // 한글 2000자(6KB) + JSON 이 들어가게
const TXT_MAX: usize = 2000;
const CLIP_MAX: usize = 64 * 1024;
const LINKS_KEEP: usize = 20;
const CONN_MAX: usize = 32;
const PER_IP: usize = 6;
const HEAD_MAX: u64 = 8192;
const HEAD_TIME: Duration = Duration::from_secs(10);
const PAGE: &str = include_str!("mobile.html");

struct St {
    stop: Option<Arc<AtomicBool>>,
    port: u16,
    token: Option<(String, Instant)>,
    fails: HashMap<IpAddr, (u32, Instant, Option<Instant>)>,
    /// 폰 id → (열린 WS 수, 끊기 깃발)
    live: HashMap<String, (usize, Arc<AtomicBool>)>,
    uploading: Vec<String>,
    active: Instant,
    links: Vec<Value>,
}

fn st() -> std::sync::MutexGuard<'static, St> {
    static S: OnceLock<Mutex<St>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(St { stop: None, port: PORT, token: None, fails: HashMap::new(), live: HashMap::new(), uploading: vec![], active: Instant::now(), links: vec![] }))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

fn hex(b: &[u8]) -> String {
    crate::link_files::hex(b)
}

fn sha(s: &str) -> String {
    hex(&Sha256::digest(s.as_bytes()))
}

fn changed(app: &AppHandle) {
    let _ = app.emit("mobile", info(app));
}

/* ── 붙은 폰: store `mobile.phones` = [{id, hash(세션 sha256), name, at, seen}] ── */

/// mobile.phones 읽기→고치기→쓰기를 한 번에 하나씩 (끊은 폰이 다른 요청의 낡은 사본으로 되살아나지 않게)
fn ph_lock() -> std::sync::MutexGuard<'static, ()> {
    static L: Mutex<()> = Mutex::new(());
    L.lock().unwrap_or_else(|e| e.into_inner())
}

/// 지운 폰의 열린 WS 를 끊는다
fn cut(ids: &[String]) {
    let s = st();
    for id in ids {
        if let Some(l) = s.live.get(id) {
            l.1.store(true, Ordering::Relaxed);
        }
    }
}

fn phones(app: &AppHandle) -> Vec<Value> {
    app.store("hera.json").ok().and_then(|s| s.get("mobile.phones")).and_then(|v| v.as_array().cloned()).unwrap_or_default()
}

fn save_phones(app: &AppHandle, v: Vec<Value>) {
    if let Ok(s) = app.store("hera.json") {
        s.set("mobile.phones", json!(v));
        let _ = s.save();
    }
}

/// 사용자 에이전트 → 보이는 이름 (순수 — 시험)
pub fn phone_name(ua: &str) -> String {
    if ua.contains("iPhone") {
        return "iPhone".into();
    }
    if ua.contains("iPad") {
        return "iPad".into();
    }
    if let Some(i) = ua.find("Android") {
        // "Linux; Android 14; SM-S918N) …" → 기종
        let model = ua[i..].split([';', ')']).nth(1).map(str::trim).filter(|m| !m.is_empty() && *m != "K" && m.len() <= 24);
        return model.map_or("Android 폰".into(), |m| format!("Android · {m}"));
    }
    "폰".into()
}

/// 쿠키 `hs` 값 (64 hex)
fn secret_of(cookie: &str) -> Option<&str> {
    cookie.split(';').map(str::trim).find_map(|c| c.strip_prefix("hs=")).filter(|s| s.len() == 64)
}

/// 쿠키 `hs` + 맺은 IP → 붙은 폰 id (하루 안 쓰면 끝). seen 은 1분에 한 번만 쓴다
fn session(app: &AppHandle, cookie: &str, ip: IpAddr) -> Option<String> {
    let h = sha(secret_of(cookie)?);
    let _g = ph_lock();
    let mut all = phones(app);
    let now = now_ms();
    let i = all.iter().position(|p| p["hash"].as_str().is_some_and(|x| crate::control::same(x, &h)))?;
    if all[i]["ip"].as_str() != Some(ip.to_string().as_str()) {
        return None; // 쿠키를 가로채 다른 기기에서 써도 안 된다 (폰 IP 가 바뀌면 QR 을 다시 찍는다)
    }
    let seen = all[i]["seen"].as_i64().unwrap_or(0);
    if now - seen > SESSION_MS {
        let gone = all.remove(i);
        save_phones(app, all);
        cut(&[gone["id"].as_str().unwrap_or("").to_string()]);
        return None;
    }
    let id = all[i]["id"].as_str().unwrap_or("").to_string();
    if now - seen > 60_000 {
        all[i]["seen"] = json!(now);
        save_phones(app, all);
    }
    Some(id)
}

/* ── 켜기 · 끄기 · QR ── */

pub fn info(app: &AppHandle) -> Value {
    let s = st();
    let ps: Vec<Value> = phones(app)
        .into_iter()
        .map(|p| {
            let id = p["id"].as_str().unwrap_or("").to_string();
            json!({ "id": id, "name": p["name"], "ip": p["ip"], "at": p["at"], "seen": p["seen"], "live": s.live.get(&id).is_some_and(|l| l.0 > 0) })
        })
        .collect();
    json!({
        "on": s.stop.is_some(),
        "port": s.port,
        "ip": crate::link_files::lan_ip().map(|i| i.to_string()),
        "phones": ps,
        "ips": local_ips().iter().map(|i| i.to_string()).collect::<Vec<_>>(),
        "speed": speed(app),
        "qr_left": s.token.as_ref().map(|t| TOKEN_TTL.saturating_sub(t.1.elapsed()).as_secs()),
    })
}

fn speed(app: &AppHandle) -> f64 {
    app.store("hera.json").ok().and_then(|s| s.get("mobile.speed")).and_then(|v| v.as_f64()).unwrap_or(1.6).clamp(0.4, 4.0)
}

pub fn set_on(app: &AppHandle, on: bool) -> Result<(), String> {
    let mut s = st();
    if !on {
        if let Some(stop) = s.stop.take() {
            stop.store(true, Ordering::Relaxed);
        }
        s.token = None;
        for l in s.live.values() {
            l.1.store(true, Ordering::Relaxed);
        }
        drop(s);
        clear_ai();
        changed(app);
        return Ok(());
    }
    if s.stop.is_some() {
        return Ok(());
    }
    // 껐다 바로 켜면 옛 리스너가 50ms 남짓 남는다 — 24820 을 몇 번 더 해 보고 다른 포트로 (폰 북마크가 안 깨지게)
    let first = (0..5).find_map(|i| {
        if i > 0 {
            std::thread::sleep(Duration::from_millis(30));
        }
        TcpListener::bind((Ipv4Addr::UNSPECIFIED, PORT)).ok()
    });
    let l = first.or_else(|| (PORT + 1..PORT + 10).find_map(|p| TcpListener::bind((Ipv4Addr::UNSPECIFIED, p)).ok())).ok_or("폰 연결 포트(24820~24829)를 열지 못했어요")?;
    l.set_nonblocking(true).map_err(|e| e.to_string())?;
    s.port = l.local_addr().map(|a| a.port()).unwrap_or(PORT);
    s.active = Instant::now();
    let stop = Arc::new(AtomicBool::new(false));
    s.stop = Some(stop.clone());
    drop(s);
    let a = app.clone();
    if std::thread::Builder::new().name("hera-mobile-serve".into()).spawn(move || serve(a, l, stop)).is_err() {
        st().stop = None;
        return Err("폰 연결 서버를 시작하지 못했어요".into());
    }
    crate::log_to("control.log", "mobile on");
    changed(app);
    Ok(())
}

/// 새 일회용 토큰 + QR(행마다 "1"=검은 칸). 꺼져 있으면 켠다
/// `want` = 고른 IPv4(이 PC 의 사설 주소 중 — 폰이 닿는 쪽). 없으면 기본 경로 주소, 그게 사설이 아니면 첫 사설 주소
pub fn qr(app: &AppHandle, want: Option<&str>) -> Result<Value, String> {
    let ips = local_ips();
    let ip = match want.filter(|w| !w.is_empty()) {
        Some(w) => *ips.iter().find(|i| i.to_string() == w).ok_or("이 PC 에 없는 주소예요")?,
        None => crate::link_files::lan_ip().filter(|i| ips.contains(i)).or_else(|| ips.first().copied()).ok_or("이 PC 의 사설 네트워크 주소를 찾지 못했어요(와이파이·랜 연결 확인)")?,
    };
    set_on(app, true)?;
    let tok = hex(&crate::link_files::random32()[..16]);
    let url = {
        let mut s = st();
        s.token = Some((tok.clone(), Instant::now()));
        s.active = Instant::now();
        format!("http://{ip}:{}/p?k={tok}", s.port)
    };
    let code = qrcode::QrCode::new(url.as_bytes()).map_err(|e| e.to_string())?;
    let w = code.width();
    let rows: Vec<String> = code.to_colors().chunks(w).map(|r| r.iter().map(|c| if *c == qrcode::Color::Dark { '1' } else { '0' }).collect()).collect();
    Ok(json!({ "url": url, "qr": rows, "ttl": TOKEN_TTL.as_secs(), "ip": ip.to_string() }))
}

pub fn kick(app: &AppHandle, id: &str) {
    {
        let _g = ph_lock();
        let mut all = phones(app);
        all.retain(|p| p["id"] != id);
        save_phones(app, all);
    }
    cut(&[id.to_string()]);
    changed(app);
}

pub fn set_speed(app: &AppHandle, v: f64) {
    if let Ok(s) = app.store("hera.json") {
        s.set("mobile.speed", json!(v.clamp(0.4, 4.0)));
        let _ = s.save();
    }
}

/// PC → 폰 링크 (폰 [링크] 탭이 읽는다)
pub fn push_link(url: &str, title: &str) -> Result<(), String> {
    if !ok_url(url) {
        return Err("http·https 주소만 보낼 수 있어요".into());
    }
    let mut s = st();
    s.links.insert(0, json!({ "id": format!("{:x}", now_ms()), "url": url, "title": title.chars().take(200).collect::<String>(), "at": now_ms() }));
    s.links.truncate(LINKS_KEEP);
    Ok(())
}

/// http·https 만, 2048자, 제어 문자·공백 없음 (순수 — 시험)
pub fn ok_url(u: &str) -> bool {
    (u.starts_with("http://") || u.starts_with("https://")) && u.len() <= 2048 && u.len() > 8 && u.chars().all(|c| c.is_ascii_graphic() && !"\"<>^`|{}\\".contains(c))
}

/* ── AI 알림 (0.3.1 · ara-pc 0.4.2) ── 모드 watch 가 mobile_ai 로 넣고, 폰이 GET /ai 로 읽고 POST /ask 로 답한다.
   폰으로 가는 건 요약뿐(탭 이름 · 한 줄 · 종류 · 시각 · 묻는 건이면 id). 답은 이벤트 mobile-ask 로 모드에 — 모드가 chat.respond 를 부른다. */
const AI_RING: usize = 30;
const AI_ASKS: usize = 20;
const ASK_RATE: u32 = 2; // 폰당 1초 2건

struct Ai {
    recent: VecDeque<Value>,
    asks: Vec<Value>,
    rate: HashMap<String, (Instant, u32)>,
}

fn ai() -> std::sync::MutexGuard<'static, Ai> {
    static A: OnceLock<Mutex<Ai>> = OnceLock::new();
    A.get_or_init(|| Mutex::new(Ai { recent: VecDeque::new(), asks: vec![], rate: HashMap::new() })).lock().unwrap_or_else(|e| e.into_inner())
}

/// 바뀌면 +1 — 열린 WS 가 보고 폰에 {"t":"ai"} 한 줄을 민다
static AI_SEQ: AtomicU64 = AtomicU64::new(0);

/// code- 로 시작하는 64자 이하, 영문·숫자·-·_ 만 (순수 — 시험)
pub fn ask_id_ok(id: &str) -> bool {
    id.starts_with("code-") && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// mobile_ai 인자 → 넣을 한 건 (순수 — 시험). kind = ask · wait · done · ask-gone.
/// 묻는 건의 id 는 인자 `ask` 로 받는다 — 제어 통로의 `id` 는 요청 번호(ARA pc.rs request 가 덮어씀)
pub fn ai_item(arg: &Value, now: i64) -> Result<Value, String> {
    let kind = arg["kind"].as_str().unwrap_or("");
    if !matches!(kind, "ask" | "wait" | "done" | "ask-gone") {
        return Err("kind 는 ask·wait·done·ask-gone 이에요".into());
    }
    let id = arg["ask"].as_str().unwrap_or("");
    if matches!(kind, "ask" | "ask-gone") && !ask_id_ok(id) {
        return Err("id 가 맞지 않아요".into());
    }
    // 제어 문자는 공백으로(두 줄이 붙어 다른 명령처럼 보이지 않게), 방향 바꾸기·폭 0 문자는 뺀다. 잘렸으면 "…"
    let cut = |k: &str, n: usize| {
        let s: String = arg[k].as_str().unwrap_or("").chars().map(|c| if c.is_control() { ' ' } else { c }).filter(|c| !matches!(*c as u32, 0x200B..=0x200F | 0x202A..=0x202E | 0x2066..=0x2069 | 0xFEFF)).collect();
        if s.chars().count() > n { (s.chars().take(n - 1).collect::<String>() + "…", true) } else { (s, false) }
    };
    let at = arg["at"].as_i64().filter(|t| *t > 0).unwrap_or(now);
    let (text, long) = cut("text", 120);
    let mut v = json!({ "kind": kind, "tab": cut("tab", 40).0, "text": text, "at": at });
    if matches!(kind, "ask" | "ask-gone") {
        v["id"] = json!(id);
    }
    if kind == "ask" {
        v["danger"] = json!(arg["danger"] == true || long); // 폰이 다 못 보는 긴 건은 PC 에서만 허락
    }
    Ok(v)
}

/// mobile_ai — 대기 표·최근 링에 넣고 폰에 알린다
pub fn push_ai(arg: &Value) -> Result<(), String> {
    let v = ai_item(arg, now_ms())?;
    {
        let mut a = ai();
        let id = v["id"].clone();
        match v["kind"].as_str().unwrap_or("") {
            "ask-gone" => a.asks.retain(|x| x["id"] != id),
            "ask" => {
                a.asks.retain(|x| x["id"] != id);
                a.asks.push(v);
                if a.asks.len() > AI_ASKS {
                    let old = a.asks.remove(0);
                    crate::watch::notch_alert_drop("ask", old["id"].as_str().unwrap_or("")); // 표에서 밀린 건은 노치에서도(답해도 갈 곳 없음)
                }
            }
            _ => {
                a.recent.push_front(v);
                a.recent.truncate(AI_RING);
            }
        }
    }
    AI_SEQ.fetch_add(1, Ordering::Relaxed);
    Ok(())
}

/// 폰 연결을 끄면 비운다 — 폰이 못 보는 동안의 대기 건은 다음에 켤 때 모드가 다시 넣는다
/// 허락 표(asks)는 노치도 쓰므로 남긴다 — 폰을 꺼도 노치에서 답할 수 있게
fn clear_ai() {
    let mut a = ai();
    a.recent.clear();
    a.rate.clear();
}

fn ai_view() -> Value {
    let a = ai();
    json!({ "asks": a.asks, "recent": a.recent, "seq": AI_SEQ.load(Ordering::Relaxed) })
}

/// 폰의 답 → 대기 표에서 뺄 카드, 안 되면 (상태 코드, 문구) (순수 — 시험)
pub fn ask_check(asks: &[Value], id: &str, allow: bool, locked: bool) -> Result<usize, (u16, &'static str)> {
    let i = asks.iter().position(|x| x["id"] == id).ok_or((409, "이미 답했어요"))?;
    if allow && asks[i]["danger"] == true {
        return Err((403, "위험한 건 PC 에서 허락해요"));
    }
    if allow && locked {
        return Err((423, "PC 가 잠겨 있어요")); // 거절은 잠겨 있어도 받는다
    }
    Ok(i)
}

/// 폰당 1초 ASK_RATE 건 — 넘으면 false
fn ask_rate_ok(phone: &str) -> bool {
    let mut a = ai();
    if a.rate.len() > 64 {
        a.rate.retain(|_, r| r.0.elapsed() < Duration::from_secs(1));
    }
    let r = a.rate.entry(phone.to_string()).or_insert((Instant::now(), 0));
    if r.0.elapsed() > Duration::from_secs(1) {
        *r = (Instant::now(), 0);
    }
    r.1 += 1;
    r.1 <= ASK_RATE
}

/// POST /ask {id, allow} — 받으면 표에서 빼고(두 번 누름 막기) 이벤트 mobile-ask 를 낸다
fn answer(app: &AppHandle, s: &mut TcpStream, r: &mut impl Read, req: &Req, phone: &str) -> std::io::Result<()> {
    if !ask_rate_ok(phone) {
        return send_json(s, 429, json!({ "error": "잠깐 뒤에 다시 눌러 주세요" }));
    }
    let Some(b) = body_text(r, req, 512).and_then(|t| serde_json::from_str::<Value>(&t).ok()) else {
        return send_json(s, 400, json!({ "error": "답을 읽지 못했어요" }));
    };
    let (id, allow) = (b["id"].as_str().unwrap_or("").to_string(), b["allow"] == true);
    if !ask_id_ok(&id) {
        return send_json(s, 400, json!({ "error": "id 가 맞지 않아요" }));
    }
    let lk = locked();
    let res = {
        let mut a = ai();
        let r = ask_check(&a.asks, &id, allow, lk);
        if let Ok(i) = r {
            a.asks.remove(i);
        }
        r
    };
    if let Err((code, msg)) = res {
        return send_json(s, code, json!({ "error": msg }));
    }
    AI_SEQ.fetch_add(1, Ordering::Relaxed);
    crate::watch::notch_alert_drop("ask", &id); // 폰에서 답함 → 노치 알림도 뺌
    let name = phones(app).into_iter().find(|x| x["id"] == phone).and_then(|x| x["name"].as_str().map(String::from)).unwrap_or_else(|| "폰".into());
    crate::log_to("control.log", &format!("mobile ask {id} {} {name}", if allow { "allow" } else { "deny" }));
    let _ = app.emit("mobile-ask", json!({ "id": id, "allow": allow, "phone": name }));
    send_json(s, 200, json!({ "ok": true }))
}

/// 노치에서 답함 (W3): 대기 표에서 빼고 폰 답과 같은 이벤트 mobile-ask 를 낸다 — {id, allow, phone: 이 PC 이름, via: "notch"}.
/// PC 앞이니 위험한 건 · 잠김 검사는 하지 않는다. 표에 없으면(폰에서 먼저 답함 · ask-gone) 답하지 않는다
/// 붙은 앱이 다 떠남 → 답 받을 곳 없는 허락 건을 표 · 노치에서 뺌
pub fn drop_asks() {
    let n = {
        let mut a = ai();
        let n = a.asks.len();
        a.asks.clear();
        n
    };
    if n > 0 {
        AI_SEQ.fetch_add(1, Ordering::Relaxed);
    }
    crate::watch::notch_alert_drop_kind("ask");
}

pub fn answer_pc(app: &AppHandle, id: &str, allow: bool) -> Result<(), String> {
    {
        let mut a = ai();
        let i = a.asks.iter().position(|x| x["id"] == id).ok_or("이미 답했어요")?;
        // 위험한 건(길거나 ARA 가 위험 표시)은 글 전체를 볼 수 있는 ARA 창에서만 허락 — 노치는 한 줄이라
        if allow && a.asks[i]["danger"] == true {
            return Err("위험한 건 ARA 창에서 허락해요".into());
        }
        a.asks.remove(i);
    }
    AI_SEQ.fetch_add(1, Ordering::Relaxed);
    let me = crate::link::read_cfg(app).1.me;
    let me = if me.is_empty() { "PC".to_string() } else { me };
    crate::log_to("control.log", &format!("notch ask {id} {}", if allow { "allow" } else { "deny" }));
    let _ = app.emit("mobile-ask", json!({ "id": id, "allow": allow, "phone": me, "via": "notch" }));
    Ok(())
}

/* ── 서버 ── */

/// 연결 칸: 전체 CONN_MAX, IP 당 PER_IP (폰 한 대 = WS 1 + 읽기 1~2 + 올리기 1 + 받기 1). 버리면 돌려준다
struct Slot(IpAddr);

fn slots() -> std::sync::MutexGuard<'static, (usize, HashMap<IpAddr, usize>)> {
    static L: OnceLock<Mutex<(usize, HashMap<IpAddr, usize>)>> = OnceLock::new();
    L.get_or_init(|| Mutex::new((0, HashMap::new()))).lock().unwrap_or_else(|e| e.into_inner())
}

impl Slot {
    fn take(ip: IpAddr) -> Option<Slot> {
        let mut g = slots();
        let n = g.1.get(&ip).copied().unwrap_or(0);
        if g.0 >= CONN_MAX || n >= PER_IP {
            return None;
        }
        g.0 += 1;
        g.1.insert(ip, n + 1);
        Some(Slot(ip))
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        let mut g = slots();
        g.0 = g.0.saturating_sub(1);
        if let Some(n) = g.1.get_mut(&self.0) {
            *n -= 1;
            if *n == 0 {
                g.1.remove(&self.0);
            }
        }
    }
}

fn serve(app: AppHandle, l: TcpListener, stop: Arc<AtomicBool>) {
    while !stop.load(Ordering::Relaxed) {
        match l.accept() {
            Ok((s, peer)) => {
                let Some(slot) = Slot::take(peer.ip()) else { continue }; // 전체 32 · IP 당 6 넘으면 s 는 여기서 닫힌다
                let a = app.clone();
                // 스레드를 못 만들면 그 연결만 버린다 (panic=abort 로 엔진이 죽지 않게) — 클로저와 같이 slot 이 풀린다
                let _ = std::thread::Builder::new().name("hera-mobile".into()).spawn(move || {
                    let _slot = slot;
                    let _ = s.set_nonblocking(false);
                    let _ = conn(&a, s, peer);
                });
            }
            Err(_) => {
                std::thread::sleep(Duration::from_millis(50));
                let idle = {
                    let s = st();
                    s.live.values().all(|l| l.0 == 0) && s.active.elapsed() > IDLE_OFF
                };
                if idle {
                    crate::log_to("control.log", "mobile off (30분 안 씀)");
                    let _ = set_on(&app, false);
                }
            }
        }
    }
}

/// 사설 · 링크 로컬 · 루프백(이 PC 시험)만 (순수 — 시험)
pub fn private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => v.is_private() || v.is_link_local() || v.is_loopback(),
        IpAddr::V6(v) => v.to_ipv4_mapped().is_some_and(|v| v.is_private() || v.is_link_local() || v.is_loopback()),
    }
}

/// 이 PC 의 사설 IPv4 주소들 (GetIpAddrTable) — QR 에 넣을 주소를 고른다(유선 PC · 다른 대역 와이파이 폰)
pub fn local_ips() -> Vec<Ipv4Addr> {
    use windows::Win32::NetworkManagement::IpHelper::{GetIpAddrTable, MIB_IPADDRTABLE};
    let mut size = 0u32;
    let mut out = vec![];
    unsafe {
        let _ = GetIpAddrTable(None, &mut size, false);
        if size == 0 {
            return out;
        }
        let mut buf = vec![0u64; (size as usize).div_ceil(8)]; // 8바이트 정렬
        let t = buf.as_mut_ptr() as *mut MIB_IPADDRTABLE;
        if GetIpAddrTable(Some(t), &mut size, false) != 0 {
            return out;
        }
        for r in std::slice::from_raw_parts((*t).table.as_ptr(), (*t).dwNumEntries as usize) {
            let a = Ipv4Addr::from(r.dwAddr.to_ne_bytes());
            if a.is_private() && !out.contains(&a) {
                out.push(a);
            }
        }
    }
    out
}

fn blocked(ip: IpAddr) -> bool {
    st().fails.get(&ip).and_then(|f| f.2).is_some_and(|t| t.elapsed() < BLOCK)
}

fn fail(ip: IpAddr) {
    let mut s = st();
    if s.fails.len() > 256 {
        s.fails.retain(|_, f| f.1.elapsed() < FAIL_WIN || f.2.is_some_and(|t| t.elapsed() < BLOCK));
    }
    let f = s.fails.entry(ip).or_insert((0, Instant::now(), None));
    if f.1.elapsed() > FAIL_WIN {
        *f = (0, Instant::now(), None);
    }
    f.0 += 1;
    if f.0 > FAIL_MAX {
        f.2 = Some(Instant::now());
        crate::log_to("control.log", &format!("mobile block {ip} (인증 실패 {FAIL_MAX}회 넘음)"));
    }
}

/// %XX · + 풀기 (순수 — 시험)
pub fn unpct(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' if i + 2 < b.len() => match u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("x"), 16) {
                Ok(v) => {
                    out.push(v);
                    i += 3;
                    continue;
                }
                Err(_) => out.push(b'%'),
            },
            b'+' => out.push(b' '),
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn pct(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

struct Req {
    method: String,
    path: String,
    query: HashMap<String, String>,
    h: HashMap<String, String>,
}

/// 읽기 기한: 요청 머리를 다 받을 때까지 HEAD_TIME (한 바이트씩 흘려 보내 스레드를 붙잡는 연결 막기). 머리 뒤엔 None
struct Due<R> {
    r: R,
    until: Option<Instant>,
}

impl<R: Read> Read for Due<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.until.is_some_and(|t| Instant::now() > t) {
            return Err(std::io::ErrorKind::TimedOut.into());
        }
        self.r.read(buf)
    }
}

/// 요청 머리 (8KB 까지 — 호출하는 쪽이 take(HEAD_MAX) 로 감싼다)
fn read_head(r: &mut impl BufRead) -> Option<Req> {
    let mut first = String::new();
    r.read_line(&mut first).ok()?;
    let mut it = first.split_whitespace();
    let (method, target) = (it.next()?.to_string(), it.next()?.to_string());
    let mut h = HashMap::new();
    let mut total = first.len();
    loop {
        let mut line = String::new();
        if r.read_line(&mut line).ok()? == 0 {
            return None;
        }
        total += line.len();
        if total > 8192 {
            return None;
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        let (k, v) = line.split_once(':')?;
        h.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
    }
    let (path, q) = target.split_once('?').unwrap_or((&target, ""));
    let query = q.split('&').filter_map(|kv| kv.split_once('=')).map(|(k, v)| (k.to_string(), unpct(v))).collect();
    Some(Req { method, path: path.to_string(), query, h })
}

fn send(s: &mut TcpStream, code: u16, ctype: &str, extra: &str, body: &[u8]) -> std::io::Result<()> {
    let reason = match code {
        200 => "OK",
        302 => "Found",
        303 => "See Other",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        409 => "Conflict",
        413 => "Payload Too Large",
        423 => "Locked",
        429 => "Too Many Requests",
        _ => "Error",
    };
    write!(s, "HTTP/1.1 {code} {reason}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n{extra}\r\n", body.len())?;
    s.write_all(body)?;
    s.flush()
}

fn send_json(s: &mut TcpStream, code: u16, v: Value) -> std::io::Result<()> {
    send(s, code, "application/json; charset=utf-8", "", v.to_string().as_bytes())
}

/// Host 가 이 PC 의 주소:포트인가 (DNS 리바인딩 막기)
fn host_ok(host: &str, port: u16) -> bool {
    let Some((ip, p)) = host.rsplit_once(':') else { return false };
    p.parse() == Ok(port) && (ip == "127.0.0.1" || crate::link_files::lan_ip().is_some_and(|me| me.to_string() == ip) || local_ip(ip))
}

/// 이 PC 의 다른 랜카드 주소(테더링 등)도 받는다 — 그 주소로 들어온 접속이면 그 주소에 묶어 볼 수 있다
fn local_ip(ip: &str) -> bool {
    ip.parse::<Ipv4Addr>().is_ok_and(|v| !v.is_unspecified() && std::net::UdpSocket::bind((v, 0)).is_ok())
}

fn conn(app: &AppHandle, mut s: TcpStream, peer: SocketAddr) -> std::io::Result<()> {
    let ip = peer.ip();
    // 사설 IP 만 (폰 와이파이와 PC 유선이 다른 대역일 수 있어 서브넷은 안 본다 — 대신 페어링은 PC 화면 QR 만, 세션은 맺은 IP 에 묶음)
    if !private(ip) {
        return Ok(());
    }
    s.set_read_timeout(Some(Duration::from_secs(5)))?;
    s.set_write_timeout(Some(Duration::from_secs(10)))?; // 받지 않는 연결이 스레드를 붙잡지 않게
    let mut r = BufReader::new(Due { r: s.try_clone()?, until: Some(Instant::now() + HEAD_TIME) });
    let Some(req) = read_head(&mut Read::by_ref(&mut r).take(HEAD_MAX)) else { return Ok(()) };
    r.get_mut().until = Some(Instant::now() + HEAD_TIME); // 인증 전 본문(POST /p)도 기한 안에 — 풀기는 세션 확인 뒤
    let port = st().port;
    let host = req.h.get("host").cloned().unwrap_or_default();
    if !host_ok(&host, port) {
        return send(&mut s, 400, "text/plain", "", b"bad host");
    }
    // 쓰기 요청 · WS 는 같은 출처에서만, Origin 필수 (IP 사이트는 포트가 달라도 같은 사이트라 SameSite 쿠키만으론 못 막는다)
    let (m, p) = (req.method.as_str(), req.path.as_str());
    let must = m != "GET" || p == "/ws";
    match req.h.get("origin") {
        Some(o) if *o != format!("http://{host}") => return send(&mut s, 403, "text/plain", "", b"bad origin"),
        None if must => return send(&mut s, 403, "text/plain", "", b"origin required"),
        _ => {}
    }
    // 토큰을 10번 넘게 틀린 IP 는 10분 막는다 — QR 등록(/p)은 빼고 (지난 QR 을 몇 번 찍은 폰이 새 QR 로 다시 맺을 수 있게)
    // 페이지 자체(/)도 막지 않는다 — 막힌 IP 가 지난 QR 을 찍어 /?e=qr 로 와도 빈 화면 대신 "QR 이 만료됐어요" 안내가 뜬다(페이지엔 비밀이 없음)
    if p != "/p" && p != "/" && blocked(ip) {
        return Ok(());
    }
    // 일회용 토큰 → 세션 쿠키
    // QR 주소를 열면 작은 페이지가 토큰을 POST 한다(Referrer-Policy same-origin — no-referrer 면 폼 POST 의 Origin 이 null 이 되어 막힌다) — 링크 미리보기·QR 앱의 미리 읽기(GET)가 일회용 토큰을 먹지 않게
    if m == "GET" && p == "/p" {
        let k: String = req.query.get("k").map_or("", |s| s.as_str()).chars().filter(|c| c.is_ascii_hexdigit()).take(64).collect();
        let html = format!("<!doctype html><meta charset=utf-8><meta name=viewport content=\"width=device-width\"><title>헤라</title><form method=post action=/p><input type=hidden name=k value=\"{k}\"><button style=\"font:18px sans-serif;padding:14px 28px;margin:40px auto;display:block\">이 폰 연결하기</button></form><script>document.forms[0].submit()</script>");
        return send(&mut s, 200, "text/html; charset=utf-8", "Content-Security-Policy: default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; form-action 'self'; frame-ancestors 'none'\r\nReferrer-Policy: same-origin\r\n", html.as_bytes());
    }
    if m == "POST" && p == "/p" {
        let k = body_text(&mut r, &req, 200).and_then(|b| b.trim().strip_prefix("k=").map(String::from)).unwrap_or_default();
        let ok = {
            let mut st = st();
            let good = st.token.as_ref().is_some_and(|(t, at)| at.elapsed() < TOKEN_TTL && crate::control::same(t, &k));
            if good {
                st.token = None; // 한 번만
                st.active = Instant::now();
            }
            good
        };
        if !ok {
            fail(ip);
            return send(&mut s, 303, "text/plain", "Location: /?e=qr\r\n", b"");
        }
        st().fails.remove(&ip);
        let secret = hex(&crate::link_files::random32());
        let name = phone_name(req.h.get("user-agent").map_or("", |s| s.as_str()));
        let h = sha(&secret);
        let gone: Vec<String> = {
            let _g = ph_lock();
            let mut all = phones(app);
            all.sort_by_key(|p| std::cmp::Reverse(p["seen"].as_i64().unwrap_or(0)));
            let gone = all.split_off(all.len().min(MAX_PHONES - 1)).iter().filter_map(|p| p["id"].as_str().map(String::from)).collect();
            all.push(json!({ "id": h[..8], "hash": h, "name": name, "ip": ip.to_string(), "at": now_ms(), "seen": now_ms() }));
            save_phones(app, all);
            gone
        };
        cut(&gone);
        let _ = app.emit("mobile-joined", json!({ "name": name }));
        changed(app);
        return send(&mut s, 303, "text/plain", &format!("Location: /\r\n{}", set_cookie(&secret)), b"");
    }
    if m == "GET" && p == "/" {
        let csp = format!("Content-Security-Policy: default-src 'self' 'unsafe-inline' data: blob:; connect-src 'self' ws://{host}; frame-ancestors 'none'\r\nReferrer-Policy: same-origin\r\n");
        return send(&mut s, 200, "text/html; charset=utf-8", &csp, PAGE.as_bytes());
    }
    let cookie = req.h.get("cookie").cloned().unwrap_or_default();
    // 낡은 쿠키(IP 바뀜·만료·끊김)의 401 은 세지 않는다 — 세면 그 폰이 막혀 QR 다시 찍기도 안 된다. 쿠키는 32바이트 난수라 맞히기는 못 한다
    let Some(id) = session(app, &cookie, ip) else {
        return send_json(&mut s, 401, json!({ "error": "auth" }));
    };
    r.get_mut().until = None; // 세션 뒤 본문(업로드 2GB)은 기한 없이, 읽기마다 15초
    s.set_read_timeout(Some(Duration::from_secs(15)))?;
    st().active = Instant::now();
    match (m, p) {
        ("GET", "/ws") => ws(app, s, &req, &id),
        ("GET", "/hello") => {
            let me = crate::link::read_cfg(app).1.me;
            let name = phones(app).into_iter().find(|x| x["id"] == id.as_str()).and_then(|x| x["name"].as_str().map(String::from));
            let body = json!({ "pc": me, "me": name, "locked": locked(), "ip": host }).to_string();
            send(&mut s, 200, "application/json; charset=utf-8", &secret_of(&cookie).map(set_cookie).unwrap_or_default(), body.as_bytes()) // 하루 미끄럼
        }
        ("GET", "/shelf") => send_json(&mut s, 200, shelf(app)),
        ("GET", "/links") => send_json(&mut s, 200, json!(st().links)),
        ("GET", "/ai") => send_json(&mut s, 200, ai_view()),
        ("POST", "/ask") => answer(app, &mut s, &mut r, &req, &id),
        ("GET", "/clip") => send_json(&mut s, 200, json!({ "text": crate::input::clip_get().map(|t| t.chars().take(CLIP_MAX).collect::<String>()) })),
        ("POST", "/clip") => match body_text(&mut r, &req, CLIP_MAX) {
            Some(t) => {
                crate::input::clip_set(&t);
                send_json(&mut s, 200, json!({ "ok": true }))
            }
            None => send_json(&mut s, 413, json!({ "error": "64KB 까지 보낼 수 있어요" })),
        },
        ("POST", "/open") => match body_text(&mut r, &req, 2048).map(|u| u.trim().to_string()) {
            Some(u) if ok_url(&u) => match crate::launch::sta(move || crate::launch::launch(&u)) {
                Ok(()) => send_json(&mut s, 200, json!({ "ok": true })),
                Err(e) => send_json(&mut s, 400, json!({ "error": e })),
            },
            _ => send_json(&mut s, 400, json!({ "error": "http·https 주소만 열 수 있어요" })),
        },
        ("POST", "/up") => upload(app, s, &mut r, &req, &id),
        ("GET", _) if p.starts_with("/f/") => download(app, s, &p[3..]),
        _ => send_json(&mut s, 404, json!({ "error": "없는 길" })),
    }
}

fn set_cookie(secret: &str) -> String {
    format!("Set-Cookie: hs={secret}; HttpOnly; SameSite=Strict; Path=/; Max-Age={}\r\n", SESSION_MS / 1000)
}

fn body_text(r: &mut impl Read, req: &Req, max: usize) -> Option<String> {
    let n: usize = req.h.get("content-length")?.parse().ok()?;
    if n > max {
        return None;
    }
    let mut b = vec![0; n];
    r.read_exact(&mut b).ok()?;
    String::from_utf8(b).ok()
}

/// 폰이 보는 선반 (새것부터): 파일 {id, kind:"file", name, size, at, from} · 글 {id, kind:"text", text, at, from}
fn shelf(app: &AppHandle) -> Value {
    let Ok(s) = app.store("hera.json") else { return json!([]) };
    let mut v: Vec<Value> = s
        .entries()
        .into_iter()
        .filter(|(k, _)| k.starts_with("shelf:"))
        .map(|(_, v)| match v["path"].as_str() {
            Some(p) => {
                let path = std::path::Path::new(p);
                json!({ "id": v["id"], "kind": "file", "name": path.file_name().map(|n| n.to_string_lossy().into_owned()), "size": path.metadata().map(|m| m.len()).ok(), "at": v["at"], "from": v["from"] })
            }
            None => json!({ "id": v["id"], "kind": "text", "text": v["text"], "at": v["at"], "from": v["from"] }),
        })
        .collect();
    v.sort_by_key(|x| std::cmp::Reverse(x["at"].as_i64().unwrap_or(0)));
    json!(v)
}

fn download(app: &AppHandle, mut s: TcpStream, id: &str) -> std::io::Result<()> {
    let path = app.store("hera.json").ok().and_then(|st| st.get(format!("shelf:{}", unpct(id)))).and_then(|v| v["path"].as_str().map(String::from));
    let Some(f) = path.and_then(|p| std::fs::File::open(&p).ok().map(|f| (f, p))) else {
        return send_json(&mut s, 404, json!({ "error": "선반에 없어요" }));
    };
    let (mut f, p) = f;
    let len = f.metadata()?.len();
    let name = std::path::Path::new(&p).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into());
    write!(s, "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {len}\r\nContent-Disposition: attachment; filename*=UTF-8''{}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n", pct(&name))?;
    std::io::copy(&mut f, &mut s)?;
    s.flush()
}

fn free_bytes(dir: &std::path::Path) -> Option<u64> {
    let mut free = 0u64;
    let d = windows::core::HSTRING::from(dir.as_os_str());
    unsafe { windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(&d, Some(&mut free), None, None) }.ok()?;
    Some(free)
}

fn upload(app: &AppHandle, mut s: TcpStream, r: &mut impl Read, req: &Req, id: &str) -> std::io::Result<()> {
    let Some(len) = req.h.get("content-length").and_then(|v| v.parse::<u64>().ok()) else {
        return send_json(&mut s, 400, json!({ "error": "크기를 모르는 파일이에요" }));
    };
    if len > UPLOAD_MAX {
        return send_json(&mut s, 413, json!({ "error": "한 파일 2 GB 까지 보낼 수 있어요" }));
    }
    let dir = crate::link::recv_dir(app);
    let _ = std::fs::create_dir_all(&dir);
    if free_bytes(&dir).is_some_and(|f| f < len + SPARE) {
        return send_json(&mut s, 409, json!({ "error": "PC 디스크 공간이 모자라요" }));
    }
    {
        let mut st = st();
        if st.uploading.iter().any(|x| x == id) {
            return send_json(&mut s, 429, json!({ "error": "한 번에 하나씩 올려요" }));
        }
        st.uploading.push(id.to_string());
    }
    let name = req.query.get("name").map(|n| n.chars().take(200).collect::<String>()).unwrap_or_default();
    // 임시 파일은 무작위 이름 + create_new (같은 이름을 두 폰이 같이 올려도 섞이지 않게), 끝에서 이름을 다시 고르고 덮어쓰지 않고 옮긴다
    let part = dir.join(format!(".{}.hera-part", hex(&crate::link_files::random32()[..8])));
    let res = (|| -> std::io::Result<std::path::PathBuf> {
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&part)?;
        let n = std::io::copy(&mut r.take(len), &mut f)?;
        if n != len {
            return Err(std::io::Error::other("끊겼어요"));
        }
        f.sync_all()?;
        drop(f);
        place(&part, &dir, &name)
    })();
    st().uploading.retain(|x| x != id);
    match res {
        Ok(dest) => {
            let p = dest.to_string_lossy().into_owned();
            crate::shelve(app, std::slice::from_ref(&p), "폰");
            let _ = app.store("hera.json").map(|s| s.save());
            send_json(&mut s, 200, json!({ "ok": true, "name": dest.file_name().map(|n| n.to_string_lossy().into_owned()) }))
        }
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            send_json(&mut s, 400, json!({ "error": e.to_string() }))
        }
    }
}

/// part → dir 안 새 이름 (있는 파일은 덮어쓰지 않는다 — MoveFileExW 에 REPLACE_EXISTING 없음, 그새 생기면 다른 이름으로)
fn place(part: &std::path::Path, dir: &std::path::Path, name: &str) -> std::io::Result<std::path::PathBuf> {
    use windows::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_WRITE_THROUGH};
    let from = windows::core::HSTRING::from(part.as_os_str());
    for _ in 0..8 {
        let dest = crate::link_files::safe_name(dir, name);
        let to = windows::core::HSTRING::from(dest.as_os_str());
        match unsafe { MoveFileExW(&from, &to, MOVEFILE_WRITE_THROUGH) } {
            Ok(()) => return Ok(dest),
            Err(e) if e.code() == windows::Win32::Foundation::ERROR_ALREADY_EXISTS.to_hresult() || e.code() == windows::Win32::Foundation::ERROR_FILE_EXISTS.to_hresult() => continue,
            Err(e) => return Err(std::io::Error::other(e.message())),
        }
    }
    Err(std::io::Error::other("같은 이름 파일이 계속 생겨요"))
}

/// 잠금 화면 · UAC 보안 데스크톱이면 입력 데스크톱을 열 수 없다 → SendInput 이 안 들어간다
fn locked() -> bool {
    use windows::Win32::System::StationsAndDesktops::{CloseDesktop, OpenInputDesktop, DESKTOP_CONTROL_FLAGS, DESKTOP_SWITCHDESKTOP};
    unsafe {
        match OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_SWITCHDESKTOP) {
            Ok(h) => {
                let _ = CloseDesktop(h);
                false
            }
            Err(_) => true,
        }
    }
}

/* ── 트랙패드 (WebSocket, 폰 → PC) ── */

/// 가속: 빠르게 쓸수록 멀리 (v = px/ms). 기본 speed 1.6 · 실기기에서 설정 슬라이더로 맞춘다 (순수 — 시험)
pub fn gain(speed: f64, d: f64, ms: f64) -> f64 {
    let v = d / ms.max(1.0);
    speed * (1.0 + 2.2 * (v - 0.3)).clamp(1.0, 4.0)
}

/// 키 이름 → 가상 키
fn vk(k: &str) -> Option<u16> {
    Some(match k {
        "Enter" => 0x0D,
        "Backspace" => 0x08,
        "Tab" => 0x09,
        "Esc" => 0x1B,
        "Left" => 0x25,
        "Up" => 0x26,
        "Right" => 0x27,
        "Down" => 0x28,
        "Delete" => 0x2E,
        "Home" => 0x24,
        "End" => 0x23,
        _ => return None,
    })
}

fn ws(app: &AppHandle, mut s: TcpStream, req: &Req, id: &str) -> std::io::Result<()> {
    let key = req.h.get("sec-websocket-key").cloned().unwrap_or_default();
    if !req.h.get("upgrade").is_some_and(|u| u.eq_ignore_ascii_case("websocket")) || key.is_empty() {
        return send(&mut s, 400, "text/plain", "", b"websocket only");
    }
    let mut h = sha1::Sha1::new();
    sha1::Digest::update(&mut h, key.as_bytes());
    sha1::Digest::update(&mut h, b"258EAFA5-E914-47DA-95CA-C5AB0DC85B11");
    let accept = base64::engine::general_purpose::STANDARD.encode(sha1::Digest::finalize(h));
    write!(s, "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n")?;
    s.set_read_timeout(Some(Duration::from_secs(1)))?;
    let kick = {
        let mut st = st();
        let e = st.live.entry(id.to_string()).or_insert((0, Arc::new(AtomicBool::new(false))));
        if e.0 == 0 {
            e.1 = Arc::new(AtomicBool::new(false));
        }
        e.0 += 1;
        let k = e.1.clone();
        if st.stop.is_none() {
            k.store(true, Ordering::Relaxed); // 그새 폰 연결을 껐으면 바로 끊는다
        }
        k
    };
    // 세션 확인과 live 등록 사이에 끊겼으면(kick 이 옛 깃발을 세움) 여기서 나간다
    if !phones(app).iter().any(|p| p["id"] == id) {
        kick.store(true, Ordering::Relaxed);
    }
    changed(app);
    let mut sock = tungstenite::WebSocket::from_raw_socket(s, tungstenite::protocol::Role::Server, Some(tungstenite::protocol::WebSocketConfig::default().max_message_size(Some(WS_MAX)).max_frame_size(Some(WS_MAX))));
    let sp = speed(app);
    let (mut rem, mut last, mut win, mut n, mut held) = ((0.0f64, 0.0f64), Instant::now(), Instant::now(), 0u32, 0u8);
    let mut ai_seen = AI_SEQ.load(Ordering::Relaxed);
    loop {
        if kick.load(Ordering::Relaxed) || last.elapsed() > Duration::from_secs(45) {
            break;
        }
        // AI 알림이 바뀌면 한 줄만 민다 — 폰이 /ai 를 다시 읽는다 (읽기 기한 1초라 늦어야 1초)
        let seq = AI_SEQ.load(Ordering::Relaxed);
        if seq != ai_seen {
            ai_seen = seq;
            if sock.send(tungstenite::Message::text(r#"{"t":"ai"}"#)).is_err() {
                break;
            }
        }
        let msg = match sock.read() {
            Ok(m) => m,
            Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => continue,
            Err(_) => break,
        };
        last = Instant::now();
        let Ok(t) = msg.to_text() else { continue };
        let Ok(m) = serde_json::from_str::<Value>(t) else { continue };
        let f = |k: &str| m[k].as_f64().filter(|v| v.is_finite()).unwrap_or(0.0);
        let kind = m["t"].as_str().unwrap_or("");
        // 초당 상한은 움직임·스크롤·글자만 — 버튼 떼기까지 버리면 버튼이 눌린 채 남는다
        if matches!(kind, "mv" | "w" | "txt") {
            if win.elapsed() > Duration::from_secs(1) {
                (win, n) = (Instant::now(), 0);
            }
            n += 1;
            if n > WS_RATE {
                continue;
            }
        }
        match kind {
            "mv" => {
                let (dx, dy) = (f("dx").clamp(-500.0, 500.0), f("dy").clamp(-500.0, 500.0));
                let g = gain(sp, dx.hypot(dy), f("ms"));
                let (c, fx, fy) = (crate::input::cursor(), dx * g + rem.0, dy * g + rem.1);
                let (ix, iy) = (fx.trunc(), fy.trunc());
                rem = (fx - ix, fy - iy);
                crate::input::inject(&json!({ "t": "m", "x": c.0 as f64 + ix, "y": c.1 as f64 + iy }));
            }
            "b" if matches!(f("b") as u8, 1 | 2) => {
                let (b, d) = (f("b") as u8, m["d"] == true);
                if d { held |= 1 << b } else { held &= !(1 << b) }
                crate::input::inject(&json!({ "t": "b", "b": b, "d": d }));
            }
            "w" => crate::input::inject(&json!({ "t": "w", "dx": f("dx").clamp(-1200.0, 1200.0) as i32, "dy": f("dy").clamp(-1200.0, 1200.0) as i32 })),
            "txt" => crate::input::text(&m["s"].as_str().unwrap_or("").chars().take(TXT_MAX).collect::<String>()),
            "key" => {
                if let Some(v) = m["k"].as_str().and_then(vk) {
                    crate::input::tap(v);
                }
            }
            _ => {} // "hi" = 살아 있음 (10초마다)
        }
    }
    // 끌기 도중 끊겨도 버튼이 눌린 채 남지 않게 — 이 폰이 누른 버튼만 (공용 leave 는 넘어감·다른 폰이 누른 것까지 뗀다)
    for b in [1u8, 2] {
        if held & (1 << b) != 0 {
            crate::input::inject(&json!({ "t": "b", "b": b, "d": false }));
        }
    }
    {
        let mut st = st();
        if let Some(e) = st.live.get_mut(id) {
            e.0 = e.0.saturating_sub(1);
        }
        st.active = Instant::now();
    }
    let _ = sock.close(None);
    changed(app);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_from_user_agents() {
        assert_eq!(phone_name("Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X)"), "iPhone");
        assert_eq!(phone_name("Mozilla/5.0 (Linux; Android 14; SM-S918N) AppleWebKit"), "Android · SM-S918N");
        assert_eq!(phone_name("Mozilla/5.0 (Linux; Android 10; K) AppleWebKit"), "Android 폰");
        assert_eq!(phone_name("curl/8"), "폰");
    }

    #[test]
    fn only_lan() {
        assert!(private("192.168.0.3".parse().unwrap()));
        assert!(private("10.1.2.3".parse().unwrap()));
        assert!(private("127.0.0.1".parse().unwrap()));
        assert!(!private("8.8.8.8".parse().unwrap()));
    }

    #[test]
    fn urls_and_percent() {
        assert!(ok_url("https://a.b/c?d=1"));
        assert!(!ok_url("javascript:alert(1)"));
        assert!(!ok_url("file:///C:/x"));
        assert!(!ok_url("https://a b"));
        assert_eq!(unpct("%ED%95%9C%EA%B8%80+a.txt"), "한글 a.txt");
        assert_eq!(unpct("100%"), "100%");
        assert_eq!(pct("한 a"), "%ED%95%9C%20a");
    }

    #[test]
    fn ai_items_and_answers() {
        assert!(ask_id_ok("code-123-4"));
        assert!(!ask_id_ok("x-1") && !ask_id_ok(&format!("code-{}", "a".repeat(60))) && !ask_id_ok("code-<a>"));
        assert!(ai_item(&json!({ "kind": "nope" }), 1).is_err());
        assert!(ai_item(&json!({ "kind": "ask", "ask": "bad", "id": 7 }), 1).is_err());
        let v = ai_item(&json!({ "kind": "ask", "ask": "code-1", "id": 3, "tab": "가".repeat(50), "text": "a\nb".repeat(100), "danger": false }), 7).unwrap();
        assert_eq!(v["tab"].as_str().unwrap().chars().count(), 40);
        assert_eq!(v["text"].as_str().unwrap().chars().count(), 120);
        assert!(v["text"].as_str().unwrap().starts_with("a b") && v["text"].as_str().unwrap().ends_with('…'));
        assert_eq!((v["at"].as_i64(), v["danger"].as_bool()), (Some(7), Some(true)), "잘린 건 = PC 에서만");
        let v = ai_item(&json!({ "kind": "ask", "ask": "code-1", "text": "ls\u{202E}x" }), 7).unwrap();
        assert_eq!((v["text"].as_str(), v["danger"].as_bool()), (Some("lsx"), Some(false)));
        let asks = vec![json!({ "id": "code-1", "danger": true }), json!({ "id": "code-2", "danger": false })];
        assert_eq!(ask_check(&asks, "code-9", false, false), Err((409, "이미 답했어요")));
        assert_eq!(ask_check(&asks, "code-1", true, false).unwrap_err().0, 403);
        assert_eq!(ask_check(&asks, "code-1", false, false), Ok(0));
        assert_eq!(ask_check(&asks, "code-2", true, true).unwrap_err().0, 423);
        assert_eq!(ask_check(&asks, "code-2", false, true), Ok(1), "거절은 잠겨도");
        assert_eq!(ask_check(&asks, "code-2", true, false), Ok(1));
    }

    #[test]
    fn acceleration_grows_with_speed() {
        assert_eq!(gain(1.6, 1.0, 16.0), 1.6);
        assert!(gain(1.6, 40.0, 16.0) > gain(1.6, 10.0, 16.0));
        assert_eq!(gain(1.6, 1000.0, 1.0), 1.6 * 4.0);
    }
}
