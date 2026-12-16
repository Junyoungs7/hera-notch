# Hera 기능 · 규격 (노치 앱 1.0 — 맥판도 이것과 같아야 한다)

> 원칙: **쉽고 빠르게.** 한 화면, 크기가 튀지 않게, 확인 창 없이, 짧은 한국어. 쉬는 동안 애니메이션 · 폴링 없음(노치는 닫히면 그리기 0), 움직임 줄이기를 따른다.
> 메모리(쉬는 동안 전용, WebView2 포함): **같은 방법으로 잰 헤라 0.2 배포판 이하**, 노치를 20번 열고 닫아도 10MB 넘게 늘지 않음. (예전 150MB 는 WebView2 GPU 프로세스만 약 80MB 인 바닥을 모르고 쓴 숫자 — 0.2 도 약 220MB.) W4 디버그 시험판 219MB.
> 화면: 노치 겉모습 = `OFA agent_talk/hera-notch-impl-plan.md` 9절 7 · 7-1(연기 유리), 맥 = 맥 방식 (`docs/mac-design.md`).
> 파일 채널 규격: `docs/hera-link-protocol.md`. 맥 모듈 대응: `docs/mac-port.md`. 제어 통로: `docs/engine-api.md`.

## 1. 기능 (이것 말고는 없다)

| # | 기능 | 하는 일 | 스위치 (store) |
|---|---|---|---|
| 1 | **노치** | 화면 위 가운데(또는 왼쪽 · 오른쪽 변)에 머물면 열리는 판: 기기 키(이어진 것부터 3개) · 짝 맺기 · 넘어가기 · 화면 배치 · 설정. 모든 알림이 여기 뜸. 자리 · 모니터는 노치 설정과 설정 창 › 일반 › 노치 두 곳에서 같은 키로 | `notch.place` · `notch.monitor` · `notch.dwell` · `notch.askAlerts` |
| 2 | **연결** (Hera Link) | Hera 자체 입력 엔진(input.rs)으로 마우스, 키보드, 클립보드를 맥이나 다른 Windows와 함께 씁니다. 입력, 클립보드, 파일은 암호 채널 하나(6자리 숫자 비교 페어링)로 오갑니다. 모니터 배치, 맥 키 매핑, 한/영도 여기서 다룹니다 | `link.enabled` (기본 꺼짐) · `link.cross` (노치 넘어가기 키) · `link.tap` (두 번 톡톡) |
| 3 | **클립보드 공유** | 엔진의 클립보드 동기화. 최근 복사 목록은 없다 | `link.share.clip` (기본 켬) |
| 4 | **파일 받기 · 보내기** | 받은 파일은 다운로드\Hera + 선반 저장 키(`shelf:*`) + 노치 알림(열기 · 폴더). 보내기는 흔들기 받침 · 가장자리 포탈 | — |
| 5 | **허락 알림** | ARA 가 제어 통로로 보낸 허락 건을 노치에서 허락 · 거절(위험한 건은 거절만) → 답은 제어 통로 이벤트 `mobile-ask` | `notch.askAlerts` (기본 켬) |
| 6 | **사람에게 보내기** | 같은 네트워크의 Hera 와 파일 주고받기(설정 › 일반에서 사람 추가 · 지우기) | `people.enabled` (기본 켬) |
| 7 | **폰 연결** | 폰 웹에서 트랙패드 · 파일 · 허락 답 | `mobile.*` |
| 8 | **넘어갈 때 물결 · 흔들어 커서 찾기** | 화면 끝 물결 · 커서 둘레 물결 | `ripple.enabled` · `locator.enabled` (기본 켬) |
| 9 | **화면 효과** | 날씨 · 계절 · 시간대 효과를 바탕화면에 잠깐 | `deco.enabled` (기본 **꺼짐**) |
| 10 | **설정** | 일반(시작 시 실행 · 기능 · 사람에게 보내기 · 설정 폴더) · 연결(기기 · 화면 배치 · 키보드 · 고급) · 꾸미기(화면 효과) · 정보 | — |

## 2. 화면 (윈도우 창 라벨 — 모두 `capabilities/default.json` 에 있어야 한다)

| 라벨 | 언제 | 무엇 |
|---|---|---|
| `notch` | 시작할 때 만들어 상주(투명 · 맨 위 · 포커스 안 가져감) | 위 480×400 · 옆 280×480 고정 창. 판 모양만 창 영역(SetWindowRgn, 판보다 2px 넓게)이라 그 밖은 안 그리고 클릭이 아래로. 닫히면 빈 영역. 30Hz watch 루프가 머묾 · 단축키 Ctrl+Alt+H · 알림을 보고 연다 |
| `drag` | 시작할 때 숨긴 채 상주, 파일을 끌 때만 그 모니터를 덮음 | 흔들어 받침(맥 · 사람에게 보내기) + 가장자리 포탈. 클릭 통과, 받침 rect 만 드롭 대상 |
| `settings` | 열 때 만들고 닫으면 파괴 | 보통 창 (제목 표시줄 · Alt+Tab) |
| `fx`, `fx-N` | 효과 이벤트 (꾸미기 켜짐) | 모니터마다 1개, 25초, 클릭 통과 |

트레이 아이콘: 맥이 연결되면 초록 점. 왼쪽 클릭 = 노치 열기, 오른쪽 클릭 메뉴 = 설정 · 종료. 두 번째 실행 = 노치 열기.
노치 알림: 받기 8초 · 그 밖 3초(보인 때부터 · 커서를 올리면 다시 잼) · 허락 · 짝 확인은 답할 때까지(6초 보인 뒤 "허락 N" 으로 접힘). 늘 위 노치에 열림. 전체 화면 중엔 쌓아 두고 끝나면 하나씩. Esc · 단축키로 닫으면 잠깐 알림은 버리고 묻는 알림은 접힌 채 남김(다시 열지 않음).

## 3. 동작 규칙

- **파일 끌기 감지 (윈도우)**: Hera 창 밖에서 눌러 8 논리 px 넘게 끌면(창 옮기기 `GUI_INMOVESIZE` 는 제외) `drag` 오버레이를 보이고 커서 둘레 48px 칸만 드롭 대상으로 둔다. OLE DragEnter(경로 있음)가 오면 파일 끌기 확정, 0.4초 안에 안 오면 숨기고 그 끌기는 무시.
- **흔들기 → 받침**: 파일 끌기 중 0.7초 안에 좌우 방향이 3번 넘게 바뀜, 한 번에 25 논리 px 초과 (배율만큼 키움). 받침은 커서 위 22px, 스프링 등장. '맥으로 보내기'는 맥 파일 채널이 없으면 흐리게 + '맥 Hera 연결 필요'. 끌기가 끝나면 사라진다.
- **흔들기 → 커서 찾기**: 단추를 누르지 않은 흔들기 (0.5초 안에 방향 4번, 한 번에 50 논리 px), 발동 뒤 1.5초 쉼.
- **포탈**: 맥과 이어진 가장자리 구간(`link_layout::plan` segs)까지 220 논리 px 에서 열리기 시작, 50px 안이면 다 열림 (k 0..1). 가장자리 띠(edge.rs)나 받침 '맥으로 보내기'에 놓으면 빨려 들어감(0.9초) · 섬광 · 충격파 → 보냄. 가장자리로 보낸 파일은 `offer.via = "edge"`, `edge`, `pos`.
- **효과 이벤트** (꾸미기 켜짐): 비·눈 시작 > 계절 첫날(9/1 단풍, 12/1 눈) > 시간대 변화(새벽·노을·달). 날씨는 30분마다 받아 `fx.weather` 에.
- **크래시**: 배포판은 panic = abort 라 꺼지기 직전 `crash.log` 에 이유를 남기고 한 번 다시 띄운다(1분에 한 번까지 — `restart.stamp`). ARA 가 관리하는 엔진은 다시 띄우지 않는다.
- **입력 기록**: 한/영 · 한자 · 오른쪽 Alt 를 누를 때 무엇으로 보내고 넣었는지 `input.log` 에 한 줄(1.0.5, 64KB 넘으면 새로) — 실기에서 한/영이 어디서 막히는지 본다.

## 4. 저장 (tauri-plugin-store `hera.json`, `%APPDATA%\dev.hera.dock`)

| 키 | 값 |
|---|---|
| `link.enabled` | bool |
| `link.cross` | bool (기본 true) — 노치 넘어가기 키. 끄면 커서만 안 넘어가고 연결은 그대로 (1.0.4) |
| `link.tap` | bool (기본 true) — 화면 끝에서 두 번 톡톡(0.4초 안) 쳐야 넘어가기 (1.0.4). `link.cfg.cross` 의 `"tap"` 과 옛 `doubleTap` 은 읽지 않음 |
| `link.cfg` | `{ me, side: left\|right\|top\|bottom, port, tls, doubleTap, filePort, keymap: habit\|position\|shortcuts\|custom, keyRows: [[win, mac]…], ime: hera\|capslock\|ctrl-space\|cmd-space\|off }` |
| `link.share` | `{ clip: bool }` |
| `link.key` · `link.peerPk` · `link.peerName` | 파일 채널 X25519 비밀키(hex) · 페어링한 맥 공개키 · 이름 |
| `link.layout` · `link.macMonitors` | 배치 캔버스 `{ at: { id: [x, y] } }` · 맥이 알려 준 모니터 `[{ id, rect }]` |
| `ripple.enabled` · `locator.enabled` · `deco.enabled` | bool (기본 true · true · false) |
| `shelf:<id>` | `{ id, path, at (ms), from: "pc"\|"mac", sent?: bool }` — 넣기는 Rust `shelf_add`/받음만 (최대 8) |
| `notch.place` · `notch.monitor` · `notch.dwell` · `notch.askAlerts` | `top`\|`left`\|`right` · `""`(주 모니터)\|`mouse`\|모니터 이름 · 머묾 ms(150 · 250 · 500) · 허락 알림 bool(기본 true) |
| `people:<pk>` | 등록한 사람 `{ id: pk, name, at }` |
| `people.enabled` · `people.name` | 사람에게 보내기 (기본 켜짐) · 내 이름 (비면 Windows 사용자 이름) |
| `fx.city` · `fx.coords` · `fx.weather` | 도시 · [위도, 경도] · `{ text, temp }` |

1.0 에서 쓰지 않게 된 키(`note:*` `note.color` `notes.board` `board.rect` `pet.*` `talk.unread` `ascii.idleMin`)는 **지우지 않고 그대로 둔다**(사용자 자료).
예전 키(`record:` `todo:` `event:` `chat*` `team*` `term.` `mcp.` `island.` `float.` `appbar.` `lp.` `sync.` `alarm.` `fx.enabled` …)는 시작할 때 한 번 지운다 (`lib.rs OLD_KEYS`).

## 5. 이벤트 (Rust → 웹뷰)

| 이름 | 받는 곳 | 내용 |
|---|---|---|
| `link-status` | 모두 | `{ state: off\|starting\|waiting\|connected\|blocked\|error, detail, peer, onPeer, fingerprint }` |
| `link-switch` | 모두 | `{ to, onPeer }` |
| `link-files` | 모두 | `peer{state: pairing\|ready\|closed, name, code}` · `paired` · `xfer{dir,id,name,bytes,size}` · `received{id,path}` · `sent{id,ok,error}` |
| `notch` | notch | `{ open, instant, focus, place }` — 열기 · 닫기(watch 루프) |
| `notch-alerts` | notch | 알림 목록 `[{ seq, kind: recv\|copy\|conn\|sent\|fail\|ask\|pair\|talk, title, sub, key, danger, age, folded }]` |
| `drag-start` · `pad-show` · `portal` · `portal-drop` · `drag-end` | drag | `{scale}` · `{x, y, mac, to}` · `{k, side, x, y}` · `{paths, edge, pos, x, y}` · — (좌표 = 오버레이 논리 px) |
| `settings-sec` | settings | 섹션 (`general` \| `link[:tab]` \| `deco` \| `about`) |

## 6. 명령 (웹뷰 → Rust)

`settings_open(sec)` · `close_self` · `autostart(on?)` · `report_hit_rects(rects)` · `shelf_add(paths)` · `shelf_folder` · `open_path(path)` · `fx(kind)` ·
`notch_monitors` · `notch_shape(parts)` · `notch_close` · `notch_alerts` · `notch_answer(seq, allow)` · `notch_devices` · `notch_dev(id, on)` ·
`link_status` · `link_apply` · `link_pair(ok)` · `link_unpair` · `link_devices` · `link_send(path, edge?, pos?)` · `link_plan` ·
`drag_file` · `drag_hide` · `portal_drop_here` · `people_pair(pk)` · `people_pair_ip(ip)` · `people_my_ip` · `people_confirm(ok)` · `people_near` · `people_forget(pk)` · `people_send(pk, paths)` · `update_check`.

## 7. 시험

- Rust 단위 시험은 **WSL 에서만**(이 PC 는 Sophos 가 Windows 의 cargo test 를 막음): `notch.rs` 는 `rustc --test` 로 따로. Windows 에선 `cargo check --lib --tests`, 맥은 `scripts/mac-check/check.sh`, 프런트 `npx tsc --noEmit`.
- 노치 시험판 (숨은 데스크톱 · 실제 마우스 · 키보드 · 화면 안 건드림): `scripts/notch-sim/build-sim.ps1` → `sim.py <exe> <캡처 폴더>`(제어 통로 `notch_sim` 가짜 커서 · `notch_state` 대조). 브라우저 시안 `w2_mock.py`. 보이는 화면 확인은 사람이 `show_notch.py`.

## 사람에게 보내기 (people.rs, 시안 `.omc/prototypes/people.html`)

- 같은 네트워크의 다른 Hera. 발견 = UDP 24813 비콘 `{"hera-people":1,name,port,pk}` 3초마다, 10초 안 들리면 목록에서 빠짐. 전송 = TCP 24812, 맥 채널과 같은 `link_files` 규약(같은 키 · 숫자 비교 페어링). 맥 연결(24810/24811)과 따로.
- **IP 로 추가**: 자동 찾기(브로드캐스트)가 막힌 망 — '+ 사람 추가'의 IP 칸(`people_pair_ip`, 포트 없으면 24812), 아래에 내 IP 안내. 등록하면 상대 IP 를 `people:<pk>.ip` 에 기억하고, 비콘을 그 IP 로도 직접(유니캐스트) 보내 서로 '켜짐'이 보인다. 비콘으로 IP 가 바뀐 걸 보면 기억도 바꾼다.
- **등록한 사람만** 주고받음: 모르는 사람의 접속은 '등록 요청'(받는 쪽 노치 알림 + 설정 숫자 확인)까지만, 확인 전에는 파일이 오지 않음. 파일만 (클립보드 · 마우스는 맥 전용).
- 사람 추가 · 지우기: 설정 › 일반 › 사람에게 보내기(근처 Hera 누르기 · IP 로 추가 · 숫자 확인 — 숫자 확인은 노치 알림으로도).
- 보내는 자리: 흔들기 받침의 사람 줄 · 가장자리 사람 포탈(`gates`, 켜진 사람이 있을 때, 맥이 왼쪽에 이어져 있으면 왼쪽 아니면 오른쪽, 큰 맥 포탈 대신 맥도 그 줄에).
- 받으면 선반 저장 키(`from` = 보낸 사람 이름) + 다운로드\Hera + 노치 알림. 예전 판의 톡 · 콕 찌르기 메시지는 노치 알림 한 줄로만 보인다(톡 창 · 기록은 1.0 에서 뺌).

## 여러 기기 연결 (a33)

- **역할** (`link.cfg.role`): `main` = 이 PC 마우스·키보드로 다른 기기를 움직임(저수준 훅으로 잡아서 보냄) · `sub` = 다른 PC(중심)가 이 PC 를 움직임(받아서 SendInput으로 넣음). 설정 › 연결 › 기기에서 고른다.
- **기기 목록** `link.devices` = `[{id: 파일 채널 공개키, name: 엔진 화면 이름, os: mac|win, mons}]` — 예전 한 대(맥, `link.peerPk` · `link.macMonitors`)에서 저절로 옮겨진다. 맥 이름도 그 기기가 알려 준 이름(1.0.2 — 예전 `link.cfg.peer` 는 쓰지 않음), 윈도우 기기는 그 PC 가 알려 준 이름.
- **짝 맞추기**: 받는 쪽은 중심 PC 를 비콘(UDP 24811)으로 찾거나 `link.cfg.server`(IP) 로 파일 채널(24810)에 접속 → 숫자 확인 → 중심 PC 는 기기를 더하고, 받는 쪽은 `link.serverPk/Name/Addr` 를 기억합니다(그 연결에서 온 입력만 받습니다).
- **배치**: 화면 배치 캔버스에 모든 기기 모니터 (윈도우 기기 id = `<이름>:<모니터>`). 입력 엔진 구간(link_layout Seg)이 기기마다 있습니다. 이 PC 같은 가장자리에서 기기끼리 구간이 겹치면 하나만.
- **파일 채널**: 기기마다 연결 하나(같은 기기가 다시 붙으면 예전 것만 닫음). 보낼 곳 id = `dev:<pk>` (`link_send(path, edge, pos, dev)`). 가장자리 포탈은 그 구간의 기기로.

## Hera 엔진 (0.2.0 — Deskflow 없음)

- **입력** (`input.rs`)
  - 중심 PC가 `WH_MOUSE_LL`, `WH_KEYBOARD_LL` 훅으로 입력을 잡습니다. 훅은 입력을 받을 수 있는 기기가 연결돼 있을 때만 겁니다.
  - 가장자리 구간에 닿으면 그 기기로 넘깁니다. 이때 커서는 주 모니터 가운데에 세우고, 거의 투명한 작은 창으로 모양을 숨깁니다. 움직인 만큼(delta)을 가상 커서에 더해 `m`으로 보냅니다.
  - 가상 커서가 돌아오는 구간 밖으로 나가면, 이 PC의 그 자리에서 한 칸 안쪽으로 돌아옵니다.
  - 버튼을 누른 채면 넘어가지 않습니다(파일 끌기, 포탈).
  - 넘어갈 때 눌려 있던 키는, 뗄 때 이 PC로 흘려보냅니다.
  - **Scroll Lock**: 언제든 이 PC로 돌아옵니다(비상 탈출). 돌아올 구간이 없어지면(배치·모니터가 바뀜) 저절로 돌아옵니다.
  - 2초마다 ping, 8초 동안 아무것도 안 오면 끊긴 것으로 봅니다.
  - 규격: `docs/hera-link-protocol.md` 7장.
- **클립보드**: 화면을 떠나는 쪽이 바뀐 글만 `clip`으로 보냅니다(`link.share.clip`).
- **헤드리스**: `hera.exe --headless`는 엔진만 돕니다. 창, 트레이, 노치, 알림, 물결, WebView가 모두 없습니다(`attach` 에 `notch:false`). `hera.exe`를 다시 실행하면 같은 프로세스에 화면이 켜집니다.
- **오버레이** (0.2.1): `hera.exe --overlay`는 엔진 + 바탕화면 오버레이(물결 · 끌기 받침 · 포탈 · 가장자리 띠)만 돕니다. 트레이, 노치, 화면 효과는 없습니다. ARA "PC 연결" 플러그인이 씁니다.
- **ARA 관리** (0.2.1): `--managed=ara`를 함께 주면 자체 자동 업데이트와 자동 시작 등록을 하지 않습니다(ARA 플러그인 피드가 판을 올림). 규격: docs/engine-api.md 5장.
- **제어 통로** (`control.rs`): `127.0.0.1:24815`, JSON 한 줄씩, 토큰은 `%APPDATA%\dev.hera.dock\engine.json`. 규격은 `docs/engine-api.md`(ARA "PC 연결" 플러그인용).
