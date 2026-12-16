# Hera 엔진 로컬 제어 통로 (api 2)

**Hera 0.2.1 이상**에서 쓸 수 있습니다(api 1 = 0.2.0). 같은 PC의 다른 프로그램(예: ARA "PC 연결" 플러그인)이 Hera 엔진에 명령을 보내고 이벤트를 받는 통로입니다.
참조 구현은 `src-tauri/src/control.rs`입니다.

> **api 1 → 2에서 바뀐 것**
> - `unpair`: 인자가 `id` → **`dev`**로 바뀌었습니다(`id`는 요청 번호와 겹쳐서 모든 기기가 빠졌어요). 모두 빼려면 `{all: true}`를 보냅니다.
> - 더한 것: `status.mode` · `status.managed` · `status.pairing`, engine.json `source` · `exe`, 설정 `fx` · `people`, 배치 · 최근 파일 · 사람 · 선반 · `overlay` · `quit` 명령, 이벤트 `people-near` · `people-pair` · `people-files` · `shelf`.

## 0. 엔진과 화면
- 엔진은 **hera.exe 하나**입니다. dll이나 리소스 파일은 없습니다.

| 실행 | 도는 것 |
|---|---|
| `hera.exe` | 전부: 엔진 + 바탕화면 오버레이 + Hera 화면(트레이 · 패널 · 펫 · 알림 카드 · 꾸미기) |
| `hera.exe --overlay` | 엔진 + **바탕화면 오버레이만**: 물결(넘어감 · 커서 찾기), 파일 끌기 받침(선반 · 사람 · 기기 포탈), 가장자리로 끌어 보내기 띠. 트레이 · 패널 · 펫 · 알림 카드 · 꾸미기는 없어요 |
| `hera.exe --headless` | **엔진만**: 마우스·키보드 넘기기, 클립보드, 파일, 사람, 이 제어 통로. 창 · WebView 없음 |
| `… --managed=ara` (함께) | ARA 플러그인 판: **자체 자동 업데이트를 하지 않고**, 자동 시작(Run)을 등록하지 않습니다 |

- 한 PC에서 하나만 돕니다(단일 인스턴스, 식별자 `dev.hera.dock` 기준 — exe 위치와 무관).
  - 돌고 있을 때 다시 실행하면 같은 프로세스에서 화면만 더 켭니다: `--overlay` → 오버레이까지, 인자 없음 → 전부, `--headless` → 아무 일 없음. 끄는 방향(전부 → 오버레이)은 없습니다. 끄려면 `quit` 후 다시 띄웁니다.
  - 제어 통로의 `overlay` · `show_ui`도 같은 일을 합니다.
- **WebView2**: `--headless`는 필요 없습니다. `--overlay` · 화면은 WebView2 런타임이 필요합니다(Windows 11 기본 포함).
- 데이터는 `%APPDATA%\dev.hera.dock\`입니다(설정 · 기기 짝 · 사람 등록 · 키). 설치판과 플러그인판이 **같은 곳**을 쓰므로 오가도 짝을 다시 맞추지 않습니다.
- 설치판 위치는 `%LOCALAPPDATA%\Hera\hera.exe`입니다(NSIS, 사용자 설치). 설치판은 3시간마다 스스로 업데이트합니다.

## 1. 접속
1. `%APPDATA%\dev.hera.dock\engine.json`을 읽습니다. 엔진이 시작할 때마다 새로 씁니다.
   ```json
   { "port": 24815, "token": "<hex 64>", "pid": 1234, "version": "0.2.1", "api": 2, "source": "app", "exe": "C:\\Users\\…\\AppData\\Local\\Hera\\hera.exe" }
   ```
   - `source`: `app`(설치판) 또는 `ara`(`--managed=ara`로 띄움). `exe`: 지금 도는 hera.exe 전체 경로.
   - `pid` 프로세스가 없으면 엔진이 꺼진 것입니다. 띄우고 파일이 새로 써질 때까지 기다립니다.
   - 포트는 기본 24815입니다. 이미 쓰이고 있으면 빈 포트를 쓰므로, 늘 파일의 값을 씁니다.
   - **0.1.x 설치판에는 제어 통로가 없습니다**(engine.json이 없거나 예전 것). hera.exe가 돌고 있는데 접속이 안 되면 0.1.x입니다.
2. `127.0.0.1:<port>`에 TCP로 접속합니다. 루프백만 열려 있습니다.
3. 주고받는 것은 모두 **JSON 한 줄씩**입니다(UTF-8, `\n`으로 끝남).
4. 첫 줄은 `{"token":"<engine.json 의 token>"}`이고, 5초 안에 보내야 합니다.
   - 맞으면 `{"ok":true,"data":<status>}`가 옵니다.
   - 틀리면 `{"ok":false,"error":"bad token"}`이 오고 연결이 닫힙니다.

## 2. 요청 · 응답
```json
→ {"id": 1, "cmd": "status"}
← {"id": 1, "ok": true, "data": {...}}
← {"id": 2, "ok": false, "error": "모르는 cmd: x"}
```
- `id`는 요청 번호입니다. 그대로 돌려받습니다. **명령 인자 이름으로 `id`를 쓰지 않습니다.**
- 응답 사이사이에 이벤트(3장)가 섞여 옵니다. `id`가 없고 `event`가 있는 줄이 이벤트입니다.

### 엔진 · 기기
| cmd | 인자 | data |
|---|---|---|
| `status` | — | `status` (아래) |
| `devices` | — | `[{id, name, os: "mac"\|"win", files: 지금 연결됨, paired}]` |
| `enable` | `on`: bool | 연결 켜기/끄기(`link.enabled`) → `status` |
| `settings_get` | — | `{cfg, share: {clip}, fx: {ripple}, crossing, tap, people: {enabled, name}, files: {dir, custom, default}}`. `crossing` = 넘어가기(`link.cross`, 꺼도 연결은 그대로), `tap` = 두 번 톡톡 쳐야 넘어가기(`link.tap`, 0.4초). `files.dir` = 받는 폴더(지금 쓰는 곳), `custom` = 사용자가 고른 곳인가, `default` = 다운로드\Hera |
| `settings_set` | `cfg`(일부, 아래 키) · `share: {clip}` · `fx: {ripple}` · `crossing`: bool · `tap`: bool · `people: {enabled, name}` · `files: {dir}`(`""` = 기본으로, 없는 폴더는 오류) — 준 것만 바꿉니다 | 바뀐 뒤의 `settings_get` |
| `pair_confirm` | `ok`: bool | 기기 짝 맞추기 숫자 확인 (`status.pairing`이 있을 때) |
| `unpair` | `dev`: 기기 id, 또는 `all: true` | 기기 빼기. 둘 다 없으면 오류 |
| `send_file` | `path`, `dev`: 기기 id (없으면 첫 기기) | `{started: true}`. 결과는 `link-files`의 `sent` 이벤트 |
| `layout_get` | — | `{mons, plan}` (아래) |
| `layout_set` | `at: {모니터 id: [x, y] \| null}` | 기기 모니터(`mac: true`) 자리 바꾸기(`null` = 기본 자리). 준 것만 바뀝니다. 이 PC 모니터 · 모르는 id는 오류 → `layout_get` |
| `recent_files` | — | 이번 실행 동안 받은 파일(기기 · 사람) 최근 20개 `[{path, name, from, at}]`. `from` = 사람 이름 · 기기 이름 · `"mac"` |
| `overlay` | — | 헤드리스 엔진에 바탕화면 오버레이 켜기 |
| `show_ui` | — | Hera 화면 전부 켜기 |
| `quit` | — | 저장하고 엔진 끝내기(응답 뒤 0.2초) |

`settings_set`의 `cfg`에서 바꿀 수 있는 키는 다음과 같습니다.
- `me`: 이 PC 이름
- `role`: `main`(이 PC가 중심) 또는 `sub`(다른 PC가 이 PC를 움직임)
- `server`: sub일 때 중심 PC 주소. 비우면 자동으로 찾습니다
- `side`: 첫 기기의 기본 위치, `left`\|`right`\|`top`\|`bottom` (기기별 위치는 `layout_set`)
- `keymap`: 맥 수식키, `habit`\|`position`\|`shortcuts`\|`custom`
- `keyRows`
- `filePort`: 연결 포트, 기본 24810

`fx.ripple`은 물결(기본 켬), `people.enabled`는 사람에게 보내기(기본 켬), `people.name`은 다른 사람에게 보이는 내 이름(40자, 비우면 Windows 사용자 이름)입니다.

`status`는 다음과 같습니다.
```json
{
  "version": "0.2.1", "mode": "headless|overlay|ui", "ui": false, "managed": true,
  "on": true, "me": "DEV-PC", "role": "main",
  "pairing": null,
  "link": { "state": "off|waiting|connected", "detail": "", "peer": "MacBook · LAPTOP", "onPeer": false },
  "devices": [{ "id": "<pk hex>", "name": "MacBook", "os": "mac", "files": true, "paired": true }]
}
```
- `mode`: 지금 화면 모드. `ui`는 오버레이가 켜졌는지(`mode != "headless"`) — api 1 호환.
- `pairing`: 기기 짝 맞추기 숫자 확인 중이면 `{name, code}`(6자리), 아니면 `null`. ARA를 늦게 켜도 확인 카드를 띄울 수 있습니다.
- `link.onPeer`: 지금 커서가 다른 기기에 있는지. `link.detail`: 알릴 말.

`layout_get`의 `mons`는 `[{id, mac, dev, rect, at}]`입니다.
- `mac: false` = 이 PC 모니터(움직일 수 없음, Windows 배치 그대로), `true` = 다른 기기 모니터(`dev` = 기기 id).
- `rect` = 그 기기 자기 좌표 `[x, y, w, h]`, `at` = 공통 캔버스 `[x, y, w, h]`(≈ 논리 px). `layout_set`은 `at`의 x, y를 바꿉니다.
- `plan.segs` = 지금 이어진 가장자리 구간, `plan` 안 설명 = 표현 못 하는 배치(겹침 등).

### 사람에게 파일 보내기
같은 네트워크의 다른 Hera 사용자. 등록(숫자 4자리 확인)한 사람끼리만 주고받습니다.

| cmd | 인자 | data |
|---|---|---|
| `people` | — | `{enabled, me: {name, pk, ip}, registered: [{pk, name, online}], near: [{pk, name}], pairing}` — `near` = 근처의 등록 안 한 사람, `pairing` = 숫자 확인 중 `{name, code, pk}` \| `null` |
| `people_pair` | `pk`(근처 사람) 또는 `ip`(`"192.168.0.12"`) | 등록 요청 시작 → 양쪽에 같은 숫자 → `people-pair` 이벤트 |
| `people_confirm` | `ok`: bool | 등록 숫자 확인 |
| `people_forget` | `pk` | 등록 지우기 |
| `people_send` | `pk`, `paths: [경로, …]`(있는 파일, 폴더 안 됨) | `{started: true}`. 결과는 `people-files` 이벤트 |

### 선반
받은 파일 · 넣은 파일을 잠깐 두는 곳(최대 8, 넘치면 오래된 것부터 빠짐). 기기 · 사람에게서 받은 파일은 저절로 들어갑니다.

| cmd | 인자 | data |
|---|---|---|
| `near` | — | 주변 PC `[{pk, name, os, role, ip, bars(0..3 — 최근에 들린 정도), state}]`. state = `connected` · `known`(짝 맺은 적 있음) · `available` · `same`(같은 역할이라 못 이음) |
| `link_connect` | `pk`(주변 목록) 또는 `ip`(주소로 추가) | 메인 = 그 서브에 초대, 서브 = 그 메인에 접속. 그 뒤는 숫자 확인 페어링(`link-files` peer pairing) |
| `shelf` | — | `[{id, path, at, from}]` 새것부터. `from` = `"pc"`(넣음) · `"mac"` · 사람/기기 이름 |
| `shelf_add` | `paths: [경로, …]`(있는 파일, 폴더 안 됨) | 넣은 뒤 목록 |
| `shelf_remove` | `item`: 선반 항목 id | 뺀 뒤 목록 (파일은 지우지 않음) |
| `shelf_open` | `item` | 기본 앱으로 열기 |

## 3. 이벤트
인증 뒤에는 자동으로 받습니다. 형식은 `{"event": "<이름>", "data": ...}`입니다.

| event | data |
|---|---|
| `link-status` | `status.link`와 같은 모양. 연결됨/끊김/넘어감마다 |
| `link-devices` | `null`. 기기 목록이 바뀜 → `devices`로 다시 읽기 |
| `link-switch` | `{to: 이름, onPeer: bool}`. 커서가 넘어감 |
| `link-files` | `{kind, ...}` (아래) |
| `people-near` | 근처 목록 `[{pk, name, known}]`. 나타남 · 사라짐 · 등록 때 → 필요하면 `people`로 다시 읽기 |
| `people-pair` | 등록 숫자 확인 `{name, code, pk}`, 끝나면(확인 · 취소 · 끊김) `null` |
| `people-files` | `link-files`의 `xfer` · `received` · `sent`와 같은 모양 + `pk` · `from`(사람 이름) |
| `shelf` | `null`. 선반이 바뀜 → `shelf`로 다시 읽기 |
| `link-near` | `near` 와 같은 목록. 주변 PC 가 생기거나 없어지거나 역할이 바뀜 |
| `files-dir` | `{gone, dir}`. 고른 받는 폴더가 없어져 기본(`dir`)으로 돌아감 — 받을 때·`settings_get` 때 알아챈다 |

`link-files`의 `kind`별 내용입니다.
- `peer`: `{state: pairing|ready|closed, name, code(6자리, pairing일 때), pk}`
- `paired`: `{pk, name, os}`
- `xfer`: `{dir: in|out, id, name, bytes, size}` (여기 `id`는 전송 번호)
- `received`: `{id, path, meta}`. 받은 파일은 `%USERPROFILE%\Downloads\Hera\`에 있습니다
- `sent`: `{id, ok, error}`
- `msg`: 기타

## 4. 짝 맞추기 흐름 (플러그인 화면에서)
1. 중심 PC에서 `enable {on:true}`를 보냅니다.
2. 새 기기(맥 Hera, 또는 받는 쪽으로 둔 다른 Windows Hera)가 중심 PC를 찾아 접속합니다.
3. `link-files {kind:"peer", state:"pairing", code:"123456", name}` 이벤트가 옵니다(늦게 붙었으면 `status.pairing`). 양쪽 숫자가 같으면 `pair_confirm {ok:true}`를 보냅니다.
4. `paired`, 이어서 `peer ready` 이벤트가 오고 `link-devices`가 바뀝니다.

## 5. ARA 플러그인 판 (`--managed=ara`)
- 플러그인은 `bin/hera.exe` 하나를 품고 `hera.exe --overlay --managed=ara`(또는 `--headless --managed=ara`)로 띄웁니다.
- 띄우기 전 판정 순서:
  1. engine.json의 `pid`가 살아 있고 토큰으로 접속되면 → 그 엔진을 씁니다(설치판이든 플러그인판이든).
  2. hera.exe가 돌고 있는데 접속이 안 되면 → 0.1.x 설치판입니다. 사용자에게 Hera 종료 또는 업데이트를 안내하고 자기 엔진은 띄우지 않습니다.
  3. 아무것도 안 돌면 → 플러그인의 hera.exe를 띄웁니다.
- 플러그인을 지울 때: **`status.managed`가 true(= engine.json `source: "ara"`)인 엔진에만** `quit`을 보내고 파일을 지웁니다. 설치판 엔진을 쓰고 있었으면 끄지 않습니다. **`%APPDATA%\dev.hera.dock`은 지우지 않습니다**(설치판과 함께 쓰는 데이터).
- 플러그인 엔진이 도는 중에 사용자가 설치판 `hera.exe`를 실행하면, 단일 인스턴스라서 **플러그인 엔진 프로세스에 Hera 화면이 켜집니다**(판 = 플러그인 판). 이 화면에서 자동 시작 · 업데이트 확인은 동작하지 않습니다(ARA가 관리).

## 6. 보안 · 한계
- 루프백 전용이고 토큰이 필요합니다. 토큰은 엔진을 띄울 때마다 바뀝니다. 토큰은 사용자 프로필 폴더에만 있습니다.
- 기기끼리는 X25519와 ChaCha20-Poly1305로 암호화합니다(docs/hera-link-protocol.md). 짝을 맞춘 기기만 연결됩니다.
- 관리자 권한으로 실행한 창에는 입력을 넣을 수 없습니다(Windows UIPI). Hera는 일반 권한으로 돕니다.
