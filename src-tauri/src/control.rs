// 로컬 제어 통로: 이 PC 의 다른 프로그램(ARA "PC 연결" 플러그인)이 Hera 엔진을 다룬다. 규격: OFA agent_talk\hera-engine-api.md · docs/engine-api.md
// 127.0.0.1:24815 (쓰고 있으면 빈 포트) · JSON 한 줄씩. 첫 줄은 {"token": "..."} — 토큰은 %APPDATA%\dev.hera.dock\engine.json (이 사용자만 읽는 폴더).
// 요청 {"id", "cmd", ...} → 응답 {"id", "ok", "data" | "error"}. 인증 뒤에는 이벤트 {"event", "data"} 가 섞여 온다.
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::mpsc::{sync_channel, SyncSender};
use std::sync::Mutex;

use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Listener, Manager};
use crate::HeraStore;

pub const PORT: u16 = 24815;
/// 밖으로 알리는 이벤트 (Tauri 이벤트 이름 그대로)
/// people-near = 근처·등록 목록이 바뀜 · people-pair = 등록 숫자 확인 {name, code, pk} | null · people-files = 사람과 주고받기 · shelf = 선반이 바뀜
/// files-dir = 고른 받는 폴더가 없어져 기본(다운로드\Hera)으로 돌아감 {gone, dir}
/// link-near = 주변 PC 목록이 바뀜(제어 통로 near 와 같은 모양)
/// mobile = 폰 연결 상태(mobile_get 과 같은 모양) · mobile-joined = 새 폰이 QR 로 붙음 {name} (0.3.0)
/// mobile-ask = 폰이 AI 허가 대기에 답함 {id, allow, phone} (0.3.1 — 모드가 chat.respond)
const EVENTS: [&str; 13] = ["link-status", "link-devices", "link-files", "link-switch", "people-near", "people-pair", "people-files", "shelf", "files-dir", "link-near", "mobile", "mobile-joined", "mobile-ask"];
static SUBS: Mutex<Vec<SyncSender<String>>> = Mutex::new(Vec::new());
/// attach 로 붙은 앱 이름 (연결마다 하나 — 끊기면 빠짐). W3: ARA 가 붙으면 허락 건을 보낸다
static ATTACHED: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn broadcast(line: String) {
    SUBS.lock().unwrap().retain(|s| s.try_send(line.clone()).is_ok());
}

/// 토큰 비교 (길이 · 내용 — 시간 차로 새지 않게 끝까지 본다)
pub fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// engine.json 이 ARA 가 띄운 옛 플러그인 엔진(source "ara")이면 (port, token, pid)
#[cfg_attr(not(windows), allow(dead_code))] // 맥은 ARA 플러그인 엔진이 없었다
pub fn ara_engine(json: &[u8]) -> Option<(u16, String, u32)> {
    let v: Value = serde_json::from_slice(json).ok()?;
    if v["source"] != "ara" {
        return None;
    }
    Some((u16::try_from(v["port"].as_u64()?).ok()?, v["token"].as_str()?.to_string(), u32::try_from(v["pid"].as_u64()?).ok()?))
}

/// E3 (ARA 팀 부탁): 켤 때 ARA 가 띄운 옛 엔진이 살아 있으면 그 토큰으로 quit 를 보내고 끝날 때까지 기다린 뒤 이어서 뜬다 —
/// 같은 식별자(단일 실행) · 같은 포트라 그대로면 이 앱이 그 엔진으로 넘어가고 꺼진다. ARA 4.0.3 과 헤라 1.0.0 중 무엇을 먼저 깔아도 되게.
/// tauri 보다 먼저(단일 실행 잠금 전) 부른다. 디버그 빌드는 시험판(--sim, 자료 dev.hera.notchsim)에서만 — 쓰는 ARA 엔진에 닿지 않게
#[cfg(windows)]
pub fn take_over_ara() {
    if crate::managed() || (cfg!(debug_assertions) && !crate::sim()) {
        return;
    }
    let id = if crate::sim() { "dev.hera.notchsim" } else { "dev.hera.dock" };
    let Some(file) = std::env::var_os("APPDATA").map(|a| std::path::PathBuf::from(a).join(id).join("engine.json")) else { return };
    let Some((port, token, pid)) = std::fs::read(file).ok().and_then(|b| ara_engine(&b)) else { return };
    if pid == std::process::id() || !crate::wait_pid(pid, 0) {
        return; // 이미 꺼진 엔진의 남은 파일
    }
    let asked = (|| -> std::io::Result<()> {
        let d = std::time::Duration::from_secs(3);
        let mut s = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, port).into(), d)?;
        s.set_read_timeout(Some(d))?;
        writeln!(s, "{}\n{}", json!({ "token": token }), json!({ "id": 1, "cmd": "quit" }))?;
        for line in BufReader::new(&s).lines() {
            if serde_json::from_str::<Value>(&line?).unwrap_or_default()["id"] == 1 {
                break; // quit 답 (그 엔진은 200ms 뒤 꺼진다)
            }
        }
        Ok(())
    })();
    let gone = !crate::wait_pid(pid, 8000);
    crate::log_to("control.log", &format!("take over ara engine pid {pid}: quit {} · {}", if asked.is_ok() { "sent" } else { "failed" }, if gone { "exited" } else { "still running" }));
}

pub fn start(app: &AppHandle) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, PORT)).or_else(|_| TcpListener::bind((Ipv4Addr::LOCALHOST, 0)));
    let Ok(listener) = listener else { return };
    let port = listener.local_addr().map(|a| a.port()).unwrap_or(PORT);
    let token = crate::link_files::hex(&crate::link_files::random32());
    if let Ok(dir) = app.path().app_data_dir() {
        let _ = std::fs::create_dir_all(&dir);
        let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default();
        let source = if crate::managed() { "ara" } else { "app" };
        let info = json!({ "port": port, "token": token, "pid": std::process::id(), "version": app.package_info().version.to_string(), "api": 2, "source": source, "exe": exe });
        let _ = std::fs::write(dir.join("engine.json"), serde_json::to_vec_pretty(&info).unwrap_or_default());
        // 0.2.4: "헤라 엔진이 답하지 않아요" 추적 — 어느 판·경로가 어느 포트로 떴나(토큰은 안 남긴다)
        crate::log_to("control.log", &format!("start {} pid {} port {port} source {source} exe {exe}", app.package_info().version, std::process::id()));
    }
    for ev in EVENTS {
        app.listen_any(ev, move |e| {
            let data: Value = serde_json::from_str(e.payload()).unwrap_or(Value::Null);
            broadcast(json!({ "event": ev, "data": data }).to_string());
        });
    }
    let app = crate::app();
    std::thread::Builder::new()
        .name("hera-control".into())
        .spawn(move || {
            for s in listener.incoming().flatten() {
                let token = token.clone();
                std::thread::spawn(move || {
                    let _ = serve(&app, s, &token);
                });
            }
        })
        .ok();
}

fn serve(app: &AppHandle, s: TcpStream, token: &str) -> std::io::Result<()> {
    s.set_read_timeout(Some(std::time::Duration::from_secs(5)))?;
    let mut rd = BufReader::new(s.try_clone()?);
    let mut first = String::new();
    (&mut rd).take(4096).read_line(&mut first)?; // 인증 전에는 짧은 한 줄만
    let given: Value = serde_json::from_str(first.trim()).unwrap_or_default();
    let mut w = s.try_clone()?;
    if !same(given["token"].as_str().unwrap_or(""), token) {
        writeln!(w, "{}", json!({ "ok": false, "error": "bad token" }))?;
        return Ok(());
    }
    // 인증 뒤엔 기다림 제한 없음 — 읽는 쪽(복제한 핸들)에도 풀어야 한다. Windows 는 핸들마다 따로라
    // 원래 s 만 풀면 5초 조용하면 끊겼다(이벤트만 기다리는 ARA · attach 가 5초마다 풀림)
    s.set_read_timeout(None)?;
    rd.get_ref().set_read_timeout(None)?;
    // 쓰기는 한 스레드에서 (응답 · 이벤트가 줄 단위로 섞이지 않게)
    let (tx, rx) = sync_channel::<String>(512); // 읽지 않는 상대는 가득 차면 구독에서 빠진다
    SUBS.lock().unwrap().push(tx.clone());
    std::thread::spawn(move || {
        for line in rx {
            if writeln!(w, "{line}").is_err() {
                break;
            }
        }
    });
    let t0 = std::time::Instant::now();
    // 0.2.4: hello 가 막히면(노트북 0.2.3 — 포트는 듣는데 답 없음) 어느 단계에서 멈췄는지 3초 뒤 control.log 에 남기고 계속 기다린다
    let (htx, hrx) = std::sync::mpsc::channel();
    let a = crate::app();
    std::thread::spawn(move || {
        let _ = htx.send(status(&a));
    });
    let hello = hrx.recv_timeout(std::time::Duration::from_secs(3)).or_else(|_| {
        crate::log_to("control.log", &format!("hello stuck at step {}", STEP.load(std::sync::atomic::Ordering::Relaxed)));
        hrx.recv()
    });
    let _ = tx.send(json!({ "ok": true, "data": hello.unwrap_or(Value::Null) }).to_string());
    slow("hello", t0);
    let mut attached: Option<String> = None;
    for line in rd.lines() {
        let Ok(line) = line else { break };
        let req: Value = serde_json::from_str(&line).unwrap_or_default();
        let t0 = std::time::Instant::now();
        let cmd = req["cmd"].as_str().unwrap_or("?").to_string();
        if cmd == "attach" && attached.is_none() {
            let who: String = req["app"].as_str().unwrap_or("?").chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(32).collect();
            crate::log_to("control.log", &format!("attach {who} {}", req["version"].as_str().unwrap_or("").chars().filter(|c| c.is_ascii_alphanumeric() || ".-+".contains(*c)).take(24).collect::<String>()));
            ATTACHED.lock().unwrap().push(who.clone());
            attached = Some(who);
        }
        let n = busy_start(&cmd);
        let r = handle(app, &req);
        busy_end(n);
        slow(&cmd, t0);
        let (ok, data) = match r {
            Ok(d) => (true, d),
            Err(e) => (false, json!(e)),
        };
        let reply = if ok { json!({ "id": req["id"], "ok": true, "data": data }) } else { json!({ "id": req["id"], "ok": false, "error": data }) };
        if tx.send(reply.to_string()).is_err() {
            break;
        }
    }
    if let Some(w) = attached {
        let mut a = ATTACHED.lock().unwrap();
        if let Some(i) = a.iter().position(|x| *x == w) {
            a.remove(i);
        }
        crate::log_to("control.log", &format!("detach {w}"));
        // 붙은 앱이 다 떠남(ARA 꺼짐 · 죽음) → 답 받을 곳 없는 허락 건을 노치 · 폰에서 뺌
        let none = a.is_empty();
        drop(a);
        if none {
            #[cfg(windows)]
            crate::mobile::drop_asks();
        }
    }
    // 상대가 닫음 → 소켓도 닫는다 (쓰기 스레드는 다음 쓰기에서 끝나고, 구독은 다음 알림에서 빠진다)
    let _ = s.shutdown(std::net::Shutdown::Both);
    Ok(())
}

/// 0.2.6: 지금 처리 중인 명령(번호 · 이름 · 시작 · 남김). 끝나지 않고 막힌 명령은 slow 가 못 남긴다 → 감시 스레드가 3초 넘은 것을 한 번 남긴다.
static BUSY: Mutex<Vec<(u64, String, std::time::Instant, bool)>> = Mutex::new(Vec::new());

fn busy_start(cmd: &str) -> u64 {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    static WATCH: std::sync::Once = std::sync::Once::new();
    WATCH.call_once(|| {
        std::thread::spawn(|| loop {
            std::thread::sleep(std::time::Duration::from_secs(1));
            for b in BUSY.lock().unwrap().iter_mut().filter(|b| !b.3 && b.2.elapsed().as_secs() >= 3) {
                b.3 = true;
                crate::log_to("control.log", &format!("stuck {} (3s+, step {})", b.1, STEP.load(std::sync::atomic::Ordering::Relaxed)));
            }
        });
    });
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    BUSY.lock().unwrap().push((n, cmd.to_string(), std::time::Instant::now(), false));
    n
}

fn busy_end(n: u64) {
    BUSY.lock().unwrap().retain(|b| b.0 != n);
}

/// 2초 넘게 걸린 답을 control.log 에(ARA 는 hello 10초·명령 5초를 넘으면 "답하지 않아요"로 끊는다).
fn slow(what: &str, t0: std::time::Instant) {
    let ms = t0.elapsed().as_millis();
    if ms > 2000 {
        crate::log_to("control.log", &format!("slow {what} {ms}ms"));
    }
}

/// status() 가 지금 하는 단계(1 설정 · 2 짝 맞춤 · 3 저장소 · 4 연결 상태 · 5 기기 · 0 끝) — hello 가 막혔을 때 control.log 에
static STEP: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

fn status(app: &AppHandle) -> Value {
    use std::sync::atomic::Ordering::Relaxed;
    STEP.store(1, Relaxed);
    let (on, c) = crate::link::read_cfg(app);
    STEP.store(2, Relaxed);
    let pairing = crate::link::pairing();
    STEP.store(3, Relaxed);
    let store = app.store("hera.json").ok();
    let (spk, sname) = (store.as_ref().and_then(|s| s.get("link.serverPk")), store.as_ref().and_then(|s| s.get("link.serverName")));
    STEP.store(4, Relaxed);
    let link = crate::link::status();
    STEP.store(5, Relaxed);
    let devices = crate::devices_json(app);
    STEP.store(0, Relaxed);
    json!({
        "version": app.package_info().version.to_string(),
        "ui": crate::UI.load(Relaxed),
        "mode": crate::mode(),
        "managed": crate::managed(),
        "pairing": pairing,
        "on": on,
        "me": c.me,
        "attached": *ATTACHED.lock().unwrap(),
        "ask_alerts": crate::notch_shows_asks(app),
        "role": c.role,
        // 서브: 짝 맺은 메인의 키(짝 풀기 — unpair dev) — 없으면 null
        "server_pk": spk,
        "server_name": sname,
        "link": link,
        "devices": devices,
    })
}

fn store_set(app: &AppHandle, k: &str, v: Value) -> Result<(), String> {
    let s = app.store("hera.json").map_err(|e| e.to_string())?;
    s.set(k, v);
    s.save().map_err(|e| e.to_string())
}

fn handle(app: &AppHandle, r: &Value) -> Result<Value, String> {
    let arg = |k: &str| r[k].clone();
    match r["cmd"].as_str().unwrap_or("") {
        "status" => Ok(status(app)),
        "devices" => Ok(json!(crate::devices_json(app))),
        "enable" => {
            store_set(app, "link.enabled", json!(arg("on").as_bool().ok_or("on: true/false")?))?;
            crate::link::apply();
            Ok(status(app))
        }
        "settings_get" => {
            let s = app.store("hera.json").map_err(|e| e.to_string())?;
            let get = |k: &str, d: Value| s.get(k).unwrap_or(d);
            Ok(json!({
                "cfg": crate::link::read_cfg(app).1,
                "share": get("link.share", json!({})),
                "fx": { "ripple": get("ripple.enabled", json!(true)) },
                "crossing": get("link.cross", json!(true)), // 넘어가기(노치 스위치) — 꺼도 연결은 그대로
                "tap": get("link.tap", json!(true)), // 두 번 톡톡 쳐야 넘어가기
                "people": { "enabled": crate::people::enabled(app), "name": crate::people::my_name(app) },
                // 받는 폴더: dir = 지금 쓰는 곳(없어졌으면 여기서 기본으로 돌아가며 알린다), custom = 사용자가 고른 곳인가, default = 다운로드\Hera
                "files": { "dir": crate::link::recv_dir(app).display().to_string(), "custom": s.get("files.dir").is_some(), "default": crate::link::default_dir(app).display().to_string() },
            }))
        }
        // cfg 는 일부만 (me · role · server · side · keymap · keyRows · filePort · cross), share = {clip}
        "settings_set" => {
            let server = arg("cfg")["server"].is_string();
            if let Some(part) = arg("cfg").as_object() {
                let mut cur = serde_json::to_value(crate::link::read_cfg(app).1).map_err(|e| e.to_string())?;
                for (k, v) in part {
                    if ["me", "role", "server", "side", "keymap", "keyRows", "filePort", "cross"].contains(&k.as_str()) {
                        cur[k] = v.clone();
                    }
                }
                serde_json::from_value::<crate::link::Cfg>(cur.clone()).map_err(|e| format!("cfg: {e}"))?;
                store_set(app, "link.cfg", cur)?;
            }
            if let Some(clip) = arg("share")["clip"].as_bool() {
                store_set(app, "link.share", json!({ "clip": clip }))?;
            }
            if let Some(on) = arg("crossing").as_bool() {
                store_set(app, "link.cross", json!(on))?;
            }
            if let Some(on) = arg("tap").as_bool() {
                store_set(app, "link.tap", json!(on))?;
            }
            if let Some(on) = arg("fx")["ripple"].as_bool() {
                store_set(app, "ripple.enabled", json!(on))?;
            }
            if let Some(on) = arg("people")["enabled"].as_bool() {
                store_set(app, "people.enabled", json!(on))?;
            }
            // 받는 폴더: "" = 기본으로. 없는 폴더는 받지 않는다
            if let Some(dir) = arg("files")["dir"].as_str() {
                let dir = dir.trim();
                if dir.is_empty() {
                    let s = app.store("hera.json").map_err(|e| e.to_string())?;
                    s.delete("files.dir");
                    s.save().map_err(|e| e.to_string())?;
                } else if !std::path::Path::new(dir).is_dir() {
                    return Err(format!("없는 폴더예요: {dir}"));
                } else {
                    store_set(app, "files.dir", json!(dir))?;
                }
            }
            if let Some(name) = arg("people")["name"].as_str() {
                let name: String = name.chars().filter(|c| !c.is_control()).take(40).collect();
                store_set(app, "people.name", json!(name.trim()))?;
            }
            crate::link::apply();
            if server {
                crate::link::server_changed(app); // 서브: 적은 메인 주소로 바로 접속(0.2.5)
            }
            handle(app, &json!({ "cmd": "settings_get" }))
        }
        "pair_confirm" => {
            crate::link::pair_confirm(arg("ok").as_bool().ok_or("ok: true/false")?);
            Ok(Value::Null)
        }
        // dev = 기기 id. 모두 빼기는 {"all": true} 로만 ("id" 는 요청 번호라 쓰지 않는다 — 빠뜨리면 모두 빠지던 문제)
        "unpair" => {
            let dev = arg("dev").as_str().map(String::from);
            if dev.is_none() && arg("all") != true {
                return Err("dev(기기 id) 또는 all: true 가 필요해요".into());
            }
            crate::link::unpair(app, dev);
            Ok(Value::Null)
        }
        // 연결 해제 (0.2.7): 짝은 두고 연결만 끊는다 — 다시 [연결](link_connect pk) 할 때까지
        "link_disconnect" => {
            crate::link::disconnect(app, arg("dev").as_str().ok_or("dev(기기 id) 가 필요해요")?);
            Ok(Value::Null)
        }
        "send_file" => {
            let path = arg("path").as_str().ok_or("path 가 필요해요")?.to_string();
            let dev = arg("dev").as_str().map(String::from);
            let a = crate::app();
            // 보내기는 오래 걸린다 → 바로 답하고 결과는 link-files 이벤트(sent)로
            std::thread::spawn(move || {
                let _ = crate::link::send_file_to(&a, &path, None, dev.as_deref());
            });
            Ok(json!({ "started": true }))
        }
        "show_ui" => {
            crate::start_later(app, true);
            Ok(Value::Null)
        }
        "overlay" => {
            crate::start_later(app, false); // 물결 · 선반 오버레이만 (끄기는 엔진을 다시 켤 때)
            Ok(Value::Null)
        }
        "quit" => {
            crate::QUITTING.store(true, std::sync::atomic::Ordering::Relaxed);
            if let Ok(s) = app.store("hera.json") {
                let _ = s.save();
            }
            let a = crate::app();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(200)); // 답이 나간 뒤
                a.exit(0);
            });
            Ok(Value::Null)
        }
        // 배치: 모든 모니터(이 PC · 기기) + 엔진이 쓰는 링크 구간. at = 캔버스 위치 (link.layout.at)
        "layout_get" => {
            let (mons, plan) = crate::link::plan(app);
            Ok(json!({ "mons": mons, "plan": plan }))
        }
        // at = { 모니터 id: [x, y] | null(기본 자리로) } — 준 것만 바꾼다
        "layout_set" => {
            let part = arg("at");
            let part = part.as_object().ok_or("at: {모니터 id: [x, y]}")?;
            let s = app.store("hera.json").map_err(|e| e.to_string())?;
            let mut cur = s.get("link.layout").unwrap_or(json!({}));
            if !cur["at"].is_object() {
                cur["at"] = json!({});
            }
            let movable: Vec<String> = crate::link::layout(app).into_iter().filter(|m| m.mac).map(|m| m.id).collect();
            for (id, v) in part {
                if !movable.contains(id) {
                    return Err(format!("at.{id}: 옮길 수 있는 기기 모니터가 아니에요 (이 PC 모니터는 Windows 배치 그대로)"));
                }
                if v.is_null() {
                    if let Some(m) = cur["at"].as_object_mut() {
                        m.remove(id);
                    }
                } else {
                    let xy: [f64; 2] = serde_json::from_value(v.clone()).map_err(|_| format!("at.{id}: [x, y]"))?;
                    if !xy.iter().all(|n| n.is_finite()) {
                        return Err(format!("at.{id}: 숫자가 아니에요"));
                    }
                    cur["at"][id] = json!(xy);
                }
            }
            store_set(app, "link.layout", cur)?;
            crate::link::apply();
            handle(app, &json!({ "cmd": "layout_get" }))
        }
        "recent_files" => Ok(json!(crate::recent_files())),
        // 주변 PC (0.2.2): 목록 · [연결](pk = 목록의 PC, ip = 주소로 추가)
        "near" => Ok(crate::link::near_json(app)),
        "link_connect" => {
            crate::link::connect_to(app, arg("pk").as_str(), arg("ip").as_str())?;
            Ok(Value::Null)
        }
        // 사람에게 파일 보내기
        "people" => Ok(crate::people::summary(app)),
        "people_pair" => {
            match (arg("pk").as_str(), arg("ip").as_str()) {
                (Some(pk), _) => crate::people::people_pair(pk.into())?,
                (None, Some(ip)) => crate::people::people_pair_ip(ip.into())?,
                _ => return Err("pk 또는 ip 가 필요해요".into()),
            }
            Ok(Value::Null)
        }
        "people_confirm" => {
            crate::people::people_confirm(arg("ok").as_bool().ok_or("ok: true/false")?);
            Ok(Value::Null)
        }
        "people_forget" => {
            crate::people::people_forget(arg("pk").as_str().ok_or("pk 가 필요해요")?.into());
            Ok(Value::Null)
        }
        "people_send" => {
            let pk = arg("pk").as_str().ok_or("pk 가 필요해요")?.to_string();
            let paths = files_arg(&arg("paths"))?;
            crate::people::people_send(pk, paths); // 결과는 people-files 이벤트(sent)
            Ok(json!({ "started": true }))
        }
        // 0.3.0 글·코드 조각을 등록한 사람에게 (받는 쪽 선반 글 카드). 결과는 people-files {kind:"sent", text:true}
        "people_text" => {
            let pk = arg("pk").as_str().ok_or("pk 가 필요해요")?.to_string();
            let text = arg("text").as_str().unwrap_or("").to_string();
            if text.trim().is_empty() {
                return Err("보낼 글이 비어 있어요".into());
            }
            if text.chars().count() > crate::people::SNIP_MAX {
                return Err(format!("{}자까지 보낼 수 있어요", crate::people::SNIP_MAX));
            }
            let a = crate::app();
            std::thread::spawn(move || crate::people::send_text(&a, &pk, &text));
            Ok(json!({ "started": true }))
        }
        // 0.3.0 폰 연결: 상태 · 켜고 끄기 · QR(일회용 토큰 5분) · 붙은 폰 끊기 · 트랙패드 속도 · PC → 폰 링크
        #[cfg(windows)]
        "mobile_get" => Ok(crate::mobile::info(app)),
        #[cfg(windows)]
        "mobile_on" => {
            crate::mobile::set_on(app, arg("on").as_bool().ok_or("on: true/false")?)?;
            Ok(crate::mobile::info(app))
        }
        #[cfg(windows)]
        "mobile_qr" => crate::mobile::qr(app, arg("ip").as_str()),
        #[cfg(windows)]
        "mobile_kick" => {
            crate::mobile::kick(app, arg("phone").as_str().ok_or("phone(폰 id) 이 필요해요")?);
            Ok(crate::mobile::info(app))
        }
        #[cfg(windows)]
        "mobile_set" => {
            crate::mobile::set_speed(app, arg("speed").as_f64().ok_or("speed 가 필요해요")?);
            Ok(crate::mobile::info(app))
        }
        // 0.3.1 AI 알림: {kind: ask·wait·done·ask-gone, ask?(허가 id — id 는 요청 번호라 못 씀), tab, text, danger?, at?}
        #[cfg(windows)]
        "mobile_ai" => {
            crate::mobile::push_ai(r)?;
            crate::notch_ask(app, r); // 노치에도 (헤라 설정 notch.askAlerts 가 켜져 있으면)
            Ok(Value::Null)
        }
        #[cfg(windows)]
        "mobile_link" => {
            crate::mobile::push_link(arg("url").as_str().unwrap_or("").trim(), arg("title").as_str().unwrap_or(""))?;
            Ok(Value::Null)
        }
        // 선반 (최대 8, 넘치면 오래된 것부터)
        "shelf" => Ok(shelf(app)),
        "shelf_add" => {
            crate::shelve(app, &files_arg(&arg("paths"))?, "pc");
            let _ = app.store("hera.json").map(|s| s.save());
            Ok(shelf(app))
        }
        "shelf_remove" => {
            let id = arg("item").as_str().ok_or("item(선반 항목 id) 이 필요해요")?.to_string();
            let s = app.store("hera.json").map_err(|e| e.to_string())?;
            s.delete(format!("shelf:{id}"));
            s.save().map_err(|e| e.to_string())?;
            Ok(shelf(app))
        }
        "shelf_open" => {
            let id = arg("item").as_str().ok_or("item(선반 항목 id) 이 필요해요")?.to_string();
            let path = app.store("hera.json").ok().and_then(|s| s.get(format!("shelf:{id}"))).and_then(|v| v["path"].as_str().map(String::from)).ok_or("선반에 없어요")?;
            crate::launch::sta(move || crate::launch::launch(&path))?;
            Ok(Value::Null)
        }
        // 노치 시험 (--sim 으로 켰을 때만): 가짜 커서 {x, y, lb?, moving?, full?} (물리 px) · 상태
        "notch_sim" if crate::sim() => {
            let num = |k: &str| arg(k).as_f64().ok_or(format!("{k}: 숫자"));
            let flag = |k: &str| arg(k).as_bool().unwrap_or(false);
            crate::watch::notch_sim((num("x")?, num("y")?, flag("lb"), flag("moving"), flag("full")));
            Ok(Value::Null)
        }
        "notch_state" if crate::sim() => Ok(crate::watch::notch_state()),
        // 여러 스레드가 동시에 설정 저장소를 n 번씩 연다 (AppHandle 복제 경합 재현). n=0 이면 지금까지 센 수
        "store_stress" if crate::sim() => {
            static DONE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let n = arg("n").as_u64().unwrap_or(0);
            let old = arg("old") == true; // 고치기 전 경로 (부를 때마다 AppHandle 복제)
            if n > 0 && arg("main") == true {
                // 메인 스레드도 같은 참조 수를 바쁘게 건드린다 (실제 PC 처럼 — 창 · 마우스 이벤트)
                std::thread::spawn(move || {
                    for _ in 0..n {
                        let _ = crate::app().run_on_main_thread(|| (0..200).for_each(|_| drop(crate::app().clone())));
                        std::thread::sleep(std::time::Duration::from_micros(200));
                    }
                });
            }
            for _ in 0..arg("threads").as_u64().unwrap_or(0) {
                let kind = arg("kind").as_str().unwrap_or("store").to_string();
                let pause = arg("pause_us").as_u64().unwrap_or(0);
                std::thread::spawn(move || {
                    let a = crate::app();
                    for _ in 0..n {
                        match kind.as_str() {
                            "win" => drop(a.get_webview_window("notch")),
                            "emit" => drop(a.emit("sim-stress", ())),
                            "clone" => drop(a.clone()),
                            _ => drop(if old { tauri_plugin_store::StoreExt::store(a, "hera.json") } else { a.store("hera.json") }.map(|s| s.get("link.enabled"))),
                        }
                        DONE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        if pause > 0 {
                            std::thread::sleep(std::time::Duration::from_micros(pause)); // 오래 돌릴 때 (PC 를 무겁게 하지 않게)
                        }
                    }
                });
            }
            Ok(json!(DONE.load(std::sync::atomic::Ordering::Relaxed)))
        }
        // 이 프로세스가 등록한 raw input 수 — 0 이어야 헤라 창이 앞에 있어도 키보드 훅이 불린다
        #[cfg(windows)]
        "raw_input" if crate::sim() => Ok(json!(crate::input::raw_input_count())),
        #[cfg(windows)]
        "input_segs" if crate::sim() => Ok(json!(crate::input::seg_count())),
        #[cfg(windows)]
        "input_tap" if crate::sim() => Ok(json!(crate::input::tap_ms())),
        // 설정 창이 store 에 바로 쓰는 것과 같게 (apply 를 부르지 않음 — store 변경 듣기가 적용하는지 보는 시험)
        "store_put" if crate::sim() => {
            store_set(app, arg("key").as_str().ok_or("key")?, arg("value"))?;
            Ok(json!(true))
        }
        // W3 붙음 확인: ARA 가 {cmd:"attach", app:"ara", version} 로 붙는다(이 연결이 끊기면 풀림).
        // 답 = 이 헤라가 노치 허락 알림을 보이는가 · 노치의 답이 오는 이벤트 이름 · 그 모양
        "attach" => Ok(json!({
            "api": 2,
            "version": app.package_info().version.to_string(),
            "notch": crate::SHELL.load(std::sync::atomic::Ordering::Relaxed), // 화면 없이 뜬 엔진(--headless 등)엔 노치가 없음
            "ask_alerts": crate::notch_shows_asks(app),
            "answer_event": "mobile-ask",
            "answer_shape": { "id": "code-…", "allow": "bool", "phone": "답한 기기 이름(노치면 이 PC 이름)", "via": "notch (노치에서 답했을 때만)" },
        })),
        // 테스트판: 가짜 알림 넣기 (tray::toast 와 같은 길)
        "notch_alert" if crate::sim() => {
            crate::watch::notch_alert(arg("kind").as_str().unwrap_or("copy"), arg("title").as_str().unwrap_or(""), arg("sub").as_str().unwrap_or(""), arg("key").as_str().unwrap_or(""), false);
            Ok(Value::Null)
        }
        "notch_answer" if crate::sim() => {
            // 노치 단추와 같은 길(tauri 명령 notch_answer)
            crate::notch_answer(arg("seq").as_u64().ok_or("seq")?, arg("allow") == true)?;
            Ok(json!(true))
        }
        "notch_key" if crate::sim() => {
            // 시험에서 Ctrl+Alt+H 대신 (시험판은 단축키를 등록하지 않음)
            crate::watch::NOTCH_KEY.store(true, std::sync::atomic::Ordering::Relaxed);
            Ok(Value::Null)
        }
        "notch_demo" if crate::sim() => {
            // W2 캡처용 가짜 알림 장면 (recv · ask · mini · main) — 진짜 알림은 W3
            app.emit_to("notch", "notch-demo", arg("view").as_str().unwrap_or("main")).map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        "notch_set" if crate::sim() => {
            // 시험에서 설정 칸 대신: monitor · dwell
            if let Some(m) = arg("monitor").as_str() {
                store_set(app, "notch.monitor", json!(m))?;
            }
            if let Some(d) = arg("dwell").as_u64() {
                store_set(app, "notch.dwell", json!(d))?;
            }
            if let Some(p) = arg("place").as_str() {
                store_set(app, "notch.place", json!(p))?;
            }
            if let Some(b) = arg("askAlerts").as_bool() {
                store_set(app, "notch.askAlerts", json!(b))?;
            }
            Ok(Value::Null)
        }
        "" => Err("cmd 가 필요해요".into()),
        c => Err(format!("모르는 cmd: {c}")),
    }
}

/// 선반 목록 (새것부터)
fn shelf(app: &AppHandle) -> Value {
    let Ok(s) = app.store("hera.json") else { return json!([]) };
    let mut v: Vec<Value> = s.entries().into_iter().filter(|(k, _)| k.starts_with("shelf:")).map(|(_, v)| v).collect();
    v.sort_by_key(|x| std::cmp::Reverse(x["at"].as_i64().unwrap_or(0)));
    json!(v)
}

/// paths: 있는 파일 경로 1개 이상 (폴더는 보낼 수 없다)
fn files_arg(v: &Value) -> Result<Vec<String>, String> {
    let paths: Vec<String> = v.as_array().ok_or("paths: [경로, …]")?.iter().filter_map(|p| p.as_str().map(String::from)).collect();
    if paths.is_empty() {
        return Err("paths 가 비어 있어요".into());
    }
    if let Some(p) = paths.iter().find(|p| !std::path::Path::new(p).is_file()) {
        return Err(format!("없는 파일이에요: {p}"));
    }
    Ok(paths)
}

#[cfg(test)]
mod tests {
    #[test]
    fn ara_engine_only_for_ara_source() {
        let ara = br#"{"port": 24815, "token": "ab", "pid": 42, "source": "ara"}"#;
        assert_eq!(super::ara_engine(ara), Some((24815, "ab".to_string(), 42)));
        assert_eq!(super::ara_engine(br#"{"port": 24815, "token": "ab", "pid": 42, "source": "app"}"#), None);
        assert_eq!(super::ara_engine(br#"{"port": 24815, "token": "ab", "pid": 42}"#), None); // 0.2 이전(출처 없음)은 건드리지 않음
        assert_eq!(super::ara_engine(br#"{"port": 99999, "token": "ab", "pid": 42, "source": "ara"}"#), None);
        assert_eq!(super::ara_engine(b"not json"), None);
    }

    use super::*;

    #[test]
    fn token_compare() {
        assert!(same("abc", "abc"));
        assert!(!same("abc", "abd"));
        assert!(!same("abc", "abcd"));
        assert!(!same("", "a"));
    }

    #[test]
    fn paths_must_exist() {
        assert!(files_arg(&json!([])).is_err());
        assert!(files_arg(&json!("x")).is_err());
        assert!(files_arg(&json!([r"C:\no\such\hera-file"])).is_err());
        let me = std::env::current_exe().unwrap().display().to_string();
        assert_eq!(files_arg(&json!([me.clone()])).unwrap(), vec![me]);
    }
}
