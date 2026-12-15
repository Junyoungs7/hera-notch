// Hera Link 주변 PC (0.2.2): 와이파이·블루투스처럼 "주변에서 연결할 수 있는 PC" 목록.
// 비콘(UDP 24811, 평문 — 신원은 숫자 비교 페어링이 확인)에 pk·role·os 를 더했다. 메인은 지금처럼 port 를 넣고(맥 Hera·옛 판이 듣고 접속),
// 서브는 port 없이 보낸다(옛 판·맥은 port 없는 비콘을 무시 → 서브에 헛접속하지 않는다).
// 24811 은 이 실 하나만 듣는다: 주변 표(NEAR) · 둘 다 메인 감지 · 메인의 초대(invite → 서브가 그 메인에 접속).
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::link_files::{self as lf, BEACON_PORT, VERSION};

/// 이만큼 안 들리면 목록에서 뺀다(비콘 3초마다 — 3번 놓치면).
pub const GONE: Duration = Duration::from_secs(10);

#[derive(Clone, Debug, PartialEq)]
pub struct Near {
    pub pk: String,
    pub name: String,
    pub os: String,
    /// "main" | "sub". 옛 판 비콘(role 없음, port 있음) = main
    pub role: String,
    pub ip: IpAddr,
    /// 메인의 파일 채널 포트(서브는 None)
    pub port: Option<u16>,
    pub seen: Instant,
    /// 최근 10초에 들린 비콘 수(신호 막대 — 세기가 아니라 들린 정도)
    pub hits: Vec<Instant>,
}

static NEAR: Mutex<Vec<Near>> = Mutex::new(Vec::new());
/// 서브: 지금 접속하러 갈 메인 (초대를 받았거나 사람이 골랐다)
/// mine = 이 PC 사람이 고른 곳([연결]·적은 주소 — 숫자 확인은 메인만, 0.2.5). 메인의 초대는 false(양쪽 확인)
static TARGET: Mutex<Option<(SocketAddr, Option<String>, bool)>> = Mutex::new(None);

/// 비콘 한 줄. port 는 메인만.
pub fn beacon_msg(name: &str, pk: &str, role: &str, port: Option<u16>) -> Value {
    let mut v = json!({ "hera": VERSION, "name": name, "pk": pk, "role": role, "os": os() });
    if let Some(p) = port {
        v["port"] = json!(p);
    }
    v
}

pub fn os() -> &'static str {
    if cfg!(target_os = "macos") { "mac" } else { "win" }
}

/// 받은 비콘 → (Near 갱신용 값) 또는 초대. 내 것·다른 버전은 None.
pub enum Heard {
    Beacon { pk: String, name: String, os: String, role: String, port: Option<u16> },
    /// 메인이 이 PC(서브)에게: 내게 접속해 (port = 메인의 파일 채널)
    Invite { pk: String, name: String, port: u16 },
}

pub fn parse(b: &[u8], me: &str) -> Option<Heard> {
    let v: Value = serde_json::from_slice(b).ok()?;
    if v["hera"].as_u64() != Some(VERSION) {
        return None;
    }
    let pk = v["pk"].as_str().unwrap_or("").to_string();
    if !pk.is_empty() && pk == me {
        return None;
    }
    let name = v["name"].as_str().unwrap_or("").chars().filter(|c| !c.is_control()).take(40).collect::<String>();
    let port = v["port"].as_u64().filter(|p| *p > 0 && *p < 65536).map(|p| p as u16);
    if v["invite"] == true {
        return Some(Heard::Invite { pk, name, port: port? });
    }
    // 옛 판(pk·role 없음) = 메인. 맥 Hera 는 아직 비콘을 내지 않는다.
    let role = match v["role"].as_str() {
        Some("sub") => "sub",
        _ => "main",
    };
    let os = v["os"].as_str().filter(|o| *o == "mac" || *o == "win").unwrap_or("win").to_string();
    // 서브는 port 를 내지 않는다. 메인인데 port 가 없으면 버린다(접속할 곳이 없음).
    if role == "main" && port.is_none() {
        return None;
    }
    Some(Heard::Beacon { pk, name, os, role: role.into(), port: if role == "main" { port } else { None } })
}

/// 표에 넣거나 갱신. 바뀌었으면(새 PC·역할·이름) true — link-near 이벤트를 낸다.
pub fn upsert(list: &mut Vec<Near>, h: Near) -> bool {
    let key = |n: &Near| if n.pk.is_empty() { n.ip.to_string() } else { n.pk.clone() };
    let k = key(&h);
    if let Some(n) = list.iter_mut().find(|n| key(n) == k) {
        let changed = n.role != h.role || n.name != h.name || n.ip != h.ip || n.port != h.port;
        n.hits.retain(|t| t.elapsed() < GONE);
        n.hits.push(h.seen);
        let hits = std::mem::take(&mut n.hits);
        *n = Near { hits, ..h };
        return changed;
    }
    list.push(Near { hits: vec![h.seen], ..h });
    true
}

/// 오래 안 들린 것을 뺀다. 뺐으면 true.
pub fn prune(list: &mut Vec<Near>) -> bool {
    let n = list.len();
    list.retain(|x| x.seen.elapsed() < GONE);
    n != list.len()
}

pub fn list() -> Vec<Near> {
    let mut l = NEAR.lock().unwrap();
    prune(&mut l);
    l.clone()
}

/// 신호 막대 0..3 (최근 10초에 들린 비콘 수 — 3초마다 오니 3~4면 가득)
pub fn bars(n: &Near) -> u8 {
    n.hits.iter().filter(|t| t.elapsed() < GONE).count().min(3) as u8
}

/// 24811 듣기 (실 하나). on_change = 표가 바뀜, on_invite = 메인의 초대.
pub fn listen(me: impl Fn() -> String + Send + 'static, on_change: impl Fn() + Send + 'static, on_invite: impl Fn(SocketAddr, String, String) + Send + 'static) {
    std::thread::Builder::new()
        .name("hera-near".into())
        .spawn(move || {
            let Ok(sock) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, BEACON_PORT)) else {
                eprintln!("link: 비콘 포트 {BEACON_PORT}를 열 수 없어요 — 주변 PC 목록이 비어요");
                return;
            };
            let _ = sock.set_read_timeout(Some(Duration::from_secs(3)));
            let mut buf = [0u8; 1024];
            loop {
                let got = sock.recv_from(&mut buf).ok();
                let mut changed = prune(&mut NEAR.lock().unwrap());
                if let Some((n, from)) = got {
                    match parse(&buf[..n], &me()) {
                        Some(Heard::Beacon { pk, name, os, role, port }) => {
                            let h = Near { pk, name, os, role, ip: from.ip(), port, seen: Instant::now(), hits: vec![] };
                            changed |= upsert(&mut NEAR.lock().unwrap(), h);
                        }
                        Some(Heard::Invite { pk, name, port }) => on_invite(SocketAddr::new(from.ip(), port), pk, name),
                        None => {}
                    }
                }
                if changed {
                    on_change();
                }
            }
        })
        .ok();
}

/// 메인 → 서브: "내게 접속해" (UDP 한 줄, 그 PC 의 24811 로)
pub fn invite(to: IpAddr, name: &str, pk: &str, port: u16) -> Result<(), String> {
    let msg = json!({ "hera": VERSION, "invite": true, "name": name, "pk": pk, "port": port }).to_string();
    let s = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).map_err(|e| e.to_string())?;
    s.send_to(msg.as_bytes(), (to, BEACON_PORT)).map_err(|e| e.to_string())?;
    Ok(())
}

/// 서브가 다음에 접속할 곳(사람이 고름 · 초대). pk = 그 메인(알면).
pub fn set_target(a: SocketAddr, pk: Option<String>, mine: bool) {
    *TARGET.lock().unwrap() = Some((a, pk, mine));
}

pub fn take_target() -> Option<(SocketAddr, Option<String>, bool)> {
    TARGET.lock().unwrap().take()
}

pub fn has_target() -> bool {
    TARGET.lock().unwrap().is_some()
}

/// 비콘 보내기 (3초마다). what() = 지금 보낼 비콘과 직접 보낼 주소들(None = 쉼 — 꺼짐·서브인데 이어져 있음).
/// 0.2.4: 브로드캐스트는 공유기·서브넷(유선↔와이파이, 회사망)을 못 넘는다 → 기억한 주소(적은 메인 주소·지난 상대)로도 한 줄씩.
pub fn beacon_loop(what: impl Fn() -> Option<(Value, Vec<IpAddr>)> + Send + 'static) {
    std::thread::Builder::new()
        .name("hera-beacon".into())
        .spawn(move || loop {
            if let Some((v, to)) = what() {
                let b = v.to_string();
                lf::broadcast(b.as_bytes(), BEACON_PORT);
                if let Ok(s) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)) {
                    for ip in to {
                        let _ = s.send_to(b.as_bytes(), (ip, BEACON_PORT));
                    }
                }
            }
            std::thread::sleep(Duration::from_secs(3));
        })
        .ok();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip() -> IpAddr {
        IpAddr::V4(Ipv4Addr::new(10, 0, 0, 7))
    }

    #[test]
    fn beacons_old_and_new() {
        // 옛 판(0.2.1 이하) 메인 비콘 = 메인
        match parse(br#"{"hera":1,"name":"OLD","port":24810}"#, "me") {
            Some(Heard::Beacon { role, port, .. }) => assert_eq!((role.as_str(), port), ("main", Some(24810))),
            _ => panic!("old main"),
        }
        // 서브: port 없음
        let sub = beacon_msg("NOTE", "aa", "sub", None);
        assert!(sub.get("port").is_none(), "서브 비콘엔 port 가 없다 — 옛 판·맥이 헛접속하지 않게");
        match parse(sub.to_string().as_bytes(), "me") {
            Some(Heard::Beacon { role, port, pk, .. }) => assert_eq!((role.as_str(), port, pk.as_str()), ("sub", None, "aa")),
            _ => panic!("sub"),
        }
        assert!(parse(beacon_msg("ME", "me", "main", Some(1)).to_string().as_bytes(), "me").is_none(), "내 비콘");
        assert!(parse(br#"{"hera":2,"name":"x","port":1}"#, "me").is_none(), "다른 버전");
        assert!(parse(br#"{"hera":1,"name":"x","role":"main"}"#, "me").is_none(), "port 없는 메인");
        match parse(br#"{"hera":1,"invite":true,"name":"PC","pk":"bb","port":24810}"#, "me") {
            Some(Heard::Invite { pk, port, .. }) => assert_eq!((pk.as_str(), port), ("bb", 24810)),
            _ => panic!("invite"),
        }
    }

    #[test]
    fn table_changes_only_when_something_changes() {
        let mut l = vec![];
        let n = |role: &str| Near { pk: "aa".into(), name: "NOTE".into(), os: "win".into(), role: role.into(), ip: ip(), port: None, seen: Instant::now(), hits: vec![] };
        assert!(upsert(&mut l, n("sub")));
        assert!(!upsert(&mut l, n("sub")), "같은 비콘은 바뀐 것 아님");
        assert_eq!(l.len(), 1);
        assert_eq!(bars(&l[0]), 2);
        assert!(upsert(&mut l, n("main")), "역할이 바뀜");
        l[0].seen = Instant::now() - GONE - Duration::from_secs(1);
        assert!(prune(&mut l) && l.is_empty());
    }
}
