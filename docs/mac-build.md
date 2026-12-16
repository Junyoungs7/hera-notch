# 헤라 맥 빌드 (Apple Silicon)

저장소: https://github.com/Junyoungs7/hera-notch (비공개) · 가지 `main`

맥에서 직접 빌드해요. GitHub Actions 는 쓰지 않아요. M 칩 맥만 지원하고, 서명은 ad-hoc 으로 시작해요.
만든 파일은 리드가 받아 사이트에 올려요.

## 0. 지금 어디까지 됐나

| 단계 | 상태 | 맥에서 빌드하면 |
|---|---|---|
| 지금 (1.0.2 = 윈도우판) | 맥 몫 코드가 빈 자리 | 도구 확인용. 빌드는 되지만 노치는 안 나와요 |
| M1 | 다음에 Claude 가 올림 | 켜지고, 독 · ⌘Tab 에 안 보이고, 메뉴 막대 아이콘(설정 · 끄기) |
| M2~M8 | 차례로 | 6장 |

그래서 오늘 할 일은 1~3장(준비 → 받기 → 시험 빌드)이에요. M1 이 올라오면 4장 한 줄로 다시 빌드해요.

## 1. 처음 한 번 — 도구 준비

터미널에서 위에서부터 한 줄씩 해요.

```sh
xcode-select --install                                   # clang · codesign · hdiutil (창이 뜨면 설치)
/bin/bash -c "$(curl -fsSL https://raw.githubusercontent.com/Homebrew/install/HEAD/install.sh)"   # Homebrew
brew install node gh                                     # Node 20 이상 · GitHub CLI
curl https://sh.rustup.rs -sSf | sh -s -- -y             # Rust
source "$HOME/.cargo/env"
rustup default 1.95.0                                    # 윈도우와 같은 판
rustup target add aarch64-apple-darwin                   # M 칩 대상 (보통 이미 있음)
```

확인 — 아래 넷이 모두 판 번호를 보여 주면 돼요.
```sh
clang --version | head -1
node -v            # v20 이상
rustc -V           # rustc 1.95.0
gh --version | head -1
```

업데이트 주소 (사내 주소는 맥에만 두고 저장소에는 넣지 않아요 — 리드에게 받아서)
```sh
mkdir -p ~/.hera && echo '<리드가 알려 준 주소>/downloads/hera' > ~/.hera/update-base.txt
```

## 2. 저장소 받기

```sh
gh auth login                                            # GitHub.com → HTTPS → 브라우저로 로그인
gh repo clone Junyoungs7/hera-notch ~/src/hera -- -b main
cd ~/src/hera && git log --oneline -1                    # 맨 위 커밋이 보이면 됨
```

## 3. 시험 빌드 (도구 확인)

```sh
cd ~/src/hera
npm ci
npx tauri build --target aarch64-apple-darwin --bundles app \
  --config '{"build":{"devUrl":null},"bundle":{"createUpdaterArtifacts":false}}'
```

- 처음에는 10~20분 걸려요(Rust 의존성 컴파일). 두 번째부터는 몇 분이에요.
- 끝에 `Finished` 와 `Hera.app` 경로가 나오면 성공이에요.
- 이 단계에서는 켜 보지 않아도 돼요. M1 전이라 노치가 안 나와요.

## 4. 매번 빌드 (M1 부터)

```sh
cd ~/src/hera && git pull && bash scripts/build-mac.sh
```
`scripts/build-mac.sh` 는 M1 에서 Claude 가 넣어요. 스크립트가 하는 일을 손으로 하면 이 순서예요.

```sh
cd ~/src/hera && git pull
npm ci
V=$(node -p "require('./src-tauri/tauri.conf.json').version")
export HERA_UPDATE_URL="$(cat ~/.hera/update-base.txt)/latest-mac.json"
export APPLE_SIGNING_IDENTITY="-"     # ad-hoc. M6 전에 "Hera Self Sign" 으로 바꿔요 (5장)
npx tauri build --target aarch64-apple-darwin --bundles app,dmg \
  --config '{"build":{"devUrl":null},"bundle":{"createUpdaterArtifacts":false}}'
B=src-tauri/target/aarch64-apple-darwin/release/bundle
APP="$B/macos/Hera.app"
EXE="$APP/Contents/MacOS/$(ls "$APP/Contents/MacOS/" | head -1)"

# 확인 1 — 개발판이 아닌지
js=$(basename "$(ls dist/assets/*.js | head -1)")
grep -c "/assets/$js" "$EXE"          # 1 이상이어야 해요. 0 이면 넘기지 말기
grep -c "localhost:5173" "$EXE"       # 0 이어야 해요
# 확인 2 — 서명
codesign --verify --deep --strict "$APP" && codesign -dv "$APP" 2>&1 | grep -E "Identifier|Signature"

# 넘길 파일 셋
mkdir -p out
cp "$B"/dmg/Hera_*_aarch64.dmg "out/Hera_${V}_aarch64.dmg"
COPYFILE_DISABLE=1 tar -czf "out/Hera_${V}_aarch64.app.tar.gz" -C "$B/macos" Hera.app
(cd out && shasum -a 256 * > sha256.txt)
```

켜 보기: `open "$APP"`. 끌 때는 메뉴 막대 아이콘 › 끄기를 써요(강제 종료 말고).

메모
- 번들 ID 는 `dev.hera.dock` 고정이에요. 바뀌면 맥 권한을 처음부터 다시 물어요.
- `APPLE_SIGNING_IDENTITY="-"` 로 Tauri 가 ad-hoc 서명을 하는지는 M1 에서 확인해요. 안 되면 `codesign --force --deep --sign - "$APP"` 한 뒤 `hdiutil create -volname Hera -srcfolder "$APP" -ov -format UDZO "out/Hera_${V}_aarch64.dmg"` 로 dmg 를 다시 만들어요.
- 맥 아이콘(.icns)은 Tauri 가 png 로 만들어요.
- 업데이트 서명 키는 맥에 두지 않아요. 그래서 업데이트 묶음은 끄고 tar 로 직접 만들어요. 서명은 리드가 윈도우에서 해요.
- 맥에 Sophos 같은 보안 프로그램이 없으면 `cd src-tauri && cargo test` 를 돌려도 돼요.

## 5. 서명 — ad-hoc 으로 시작, M6 전에 자체 서명

| | ad-hoc (`-`) — 시작 | 자체 서명 인증서 |
|---|---|---|
| 돈 | 무료 | 무료 |
| 다른 맥에 처음 설치 | 막힘 → "그래도 열기" | 같음 |
| 업데이트 뒤 권한 | 빌드마다 신원이 바뀌어 손쉬운 사용 · 로컬 네트워크가 풀릴 수 있어요 | 인증서에 묶여 유지(M8 에서 비교) |

M1~M5 는 ad-hoc 으로 충분해요(권한이 필요 없는 노치 · 알림 · 받기 · 클립보드). **M6 넘어가기 전에 자체 서명으로 바꿔요.**

자체 서명 인증서 만들기 (한 번)
1. 키체인 접근 › 메뉴 키체인 접근 › 인증서 지원 › 인증서 생성
2. 이름 `Hera Self Sign`, 신원 유형 "자체 서명 루트", 인증서 유형 "코드 서명" → 생성
3. 만든 인증서 열기 › 신뢰 › 코드 서명 "항상 신뢰"
4. 확인: `security find-identity -p codesigning` 에 `Hera Self Sign` 이 보여요
5. `.p12` 로 내보내 저장소 · 공유 폴더가 아닌 곳에 백업. 비밀번호는 맥 키체인에만
6. 이후 빌드: `export APPLE_SIGNING_IDENTITY="Hera Self Sign"`

공증 · Developer ID(연 $99)는 쓰지 않아요.

받는 사람 안내 (사이트에 두 줄)
- 처음 한 번 열기가 막히면 시스템 설정 › 개인정보 보호 및 보안 › "그래도 열기". 또는 `xattr -dr com.apple.quarantine /Applications/Hera.app`
- ad-hoc 판 동안: 업데이트 뒤 넘어가기가 안 되면 시스템 설정 › 손쉬운 사용에서 헤라를 뺐다가 다시 켜 주세요

## 6. 넘기기와 단계별 확인

넘기기: `out/` 세 파일을 비공개 저장소 릴리스로 올려요.
```sh
gh release create mac-$V out/* --prerelease --title "mac $V"
```
리드가 받아서 sha256 대조 → 업데이트 서명(.sig) → `latest-mac.json` → 사이트에 올려요.

| 단계 | 할 일 (Claude) | 맥에서 확인 |
|---|---|---|
| M1 | Info.plist · 메뉴 막대 · `build-mac.sh` · `mac-feed.sh` | 켜지고 독 · ⌘Tab 에 안 보임, 메뉴 막대 아이콘으로 끄기 |
| M2 | 비활성 패널 · 수준 · 투명 · 클릭 통과 | 다른 앱에서 타이핑 중 노치를 열고 닫아도 포커스 그대로 · 전체 화면 위에서도 보임 |
| M3 | 노치 재기 · 하드웨어 노치에 붙기 / 외장은 그린 노치 · 커서 읽기 | 노치에 0.25초 머물면 열림 · 자라 나올 때 이음매 · 노치 크기 기록 |
| M4 | 알림 · "허락 1" 날개 · 전체 화면 판정 | 날개가 메뉴 막대 아이콘을 안 덮음 |
| M5 | 링크 · 파일 받기 · 클립보드 · 잠자기 뒤 다시 이어짐 (7장) | 윈도우에서 보낸 파일이 맥에서 받기로 뜸 · 복사가 양쪽으로 · 7장 확인표 1~4 |
| M6 | 자체 서명 → 넘어가기 받는 쪽 | 처음만 손쉬운 사용을 물음 · 윈도우 마우스 · 키보드로 맥을 움직임 · 7장 확인표 5~7 |
| M7 | ⌘⌃H · 로그인 시 켜기 · 모니터 고르기 | 단축키 안 겹침 · 재부팅 뒤 켜짐 |
| M8 | 업데이트 + 권한 유지 | 업데이트 뒤에도 넘어가기 그대로 |

폰 연결은 지금 윈도우 전용이라 맥판에서는 뒤로 미뤄요. M5 까지만으로도 맥 첫 판을 낼 수 있어요.

## 7. 연결에서 꼭 지킬 것 (윈도우 1.0.1 ~ 1.0.5 에서 고친 것)

실제로 쓰다가 나온 문제들이에요. 맥에서도 처음부터 지켜요.

| 윈도우에서 난 문제 | 원인 | 맥에서 |
|---|---|---|
| 상대가 절전해도 끊긴 줄 모름 | 소켓 제한 시간을 실제로 읽는 쪽이 아니라 원본에 걸었음 | `link_files.rs` 를 같이 쓰니 고쳐져 있어요. 새 소켓 코드를 만들면 읽고 쓰는 손잡이에 직접 걸기 |
| 헤라가 멈춤 | 연결 갱신이 잠금을 쥔 채 화면 스레드를 기다림 | 메뉴 막대 아이콘(`NSStatusItem`) · 노치 창은 `run_on_main_thread` 로 던지고 기다리지 않기. 연결 명령은 `#[tauri::command(async)]` 그대로 |
| 끊김 · 연결됨이 안 보임 | 알림이 없거나 너무 짧음 | `live_notice` 가 `conn` · `drop` 알림을 보내요. M4 에서 `watch::notch_alert` 를 채우면 떠요 |
| 다시 켜져도 늦게 이어짐 | 다시 거는 간격이 30초까지 벌어짐 | 다시 거는 쪽은 서브 = 맥이에요. `files_client` 가 3초마다 걸어요. 새로 만들지 않기 |
| 이름이 늘 "MacBook" | 설정 기본값을 보여 줌 | 상대가 알려 준 이름을 써요. 맥은 `scutil --get ComputerName` 을 알려 줘요(`pc_name`) |
| 설정 창이 앞에 있으면 키보드가 서브로 안 감 | 창 라이브러리의 raw input 이 키보드 훅을 막음 | 윈도우 중심 PC 만의 문제라 맥에는 없어요. 단, 맥의 헤라 설정 창이 앞에 있을 때도 넘어온 키가 들어가는지는 확인 |
| 혼자 쓰다가 헤라가 죽음 (1.0.2, 0xc0000374) | 비콘 스레드가 3초마다 `app.store()` 로 AppHandle 을 복제 · 해제했어요. 윈도우 tao 는 그 안의 참조 수가 `Rc` 라 메인 스레드와 동시에 고치면 어긋나요 | 맥 tao 는 채널이라 이 경합이 없어요. 그래도 규칙은 같아요. 다른 스레드에서는 `crate::app()` 을 빌려 쓰고 `app.clone()` 을 하지 않아요. 설정은 `HeraStore` 의 `app.store()` 로 읽어요(복제 없음). 윈도우는 `vendor/tao` 에서 `Arc` 로 고쳤어요(`Cargo.toml` 의 patch) |
| 노치 넘어가기를 끄면 연결이 끊김 (1.0.3) | 넘어가기 키가 연결 켜기(`link.enabled`)를 같이 썼어요 | 넘어가기는 `link.cross` 따로예요. 중심 PC(윈도우)만 읽어요. 맥 노치에 넘어가기 키를 두면 `link.enabled` 가 아니라 이 키를 써요 |
| 넘어간 뒤 오른쪽 Alt(한/영)로 한영이 안 바뀜 (1.0.4) | 윈도우 → 윈도우: 받는 쪽이 한/영을 가상 키만으로 넣어 WebView2 입력칸이 무시했어요. 윈도우 → 맥: 키를 누르고 있으면 toggle 이 여러 번 갔어요 | 맥이 받는 건 `{"t":"ime","action":"toggle"}` 하나예요(누를 때 한 번). 맥 헤라는 받으면 `TISSelectInputSource` 로 한↔영을 바꾸고 `{"t":"ime","action":"state","source":…}` 로 답해요. M6 에서 넣고 확인해요(확인표 7) |

맥에만 있는 것 (아직 코드 없음 — M5 · M6 에서)
- **App Nap**: 뒤에 있는 앱은 타이머가 늦어져요. ping 이 8초 넘게 밀리면 윈도우가 끊어요 → 이어져 있는 동안 `NSProcessInfo.beginActivity(.userInitiatedAllowingIdleSystemSleep)` 를 잡고, 끊기면 놓기. 맥이 자는 것은 막지 않아요
- **깨어남**: `NSWorkspace.didWakeNotification` 을 받으면 이어져 있던 연결을 닫아요. 그러면 `files_client` 가 바로 다시 걸어요. 맥의 `Instant` 는 자는 동안 멈춰서 8초 판정이 깬 뒤부터 세기 때문이에요
- **잠들기 전**: `NSWorkspace.willSleepNotification` 에서 눌린 키 · 버튼을 떼요(`leave` 와 같게)
- **켜면 저절로**: 로그인 시 켜기가 M7 이라, 그 전까지는 맥을 다시 켜면 헤라를 손으로 열어야 이어져요
- **한/영 (M6)**: `ime` toggle 을 받으면 `TISSelectInputSource` 로 한국어 ↔ ABC 를 바꿔요. 손쉬운 사용 권한은 필요 없어요. 맥 입력 소스에 한국어(2벌식 등)가 들어 있어야 해요. 하나뿐이면 바뀔 게 없어요. 키를 누르고 있어도 윈도우(1.0.5 부터)가 한 번만 보내니, 맥에서 따로 반복을 거르지 않아도 돼요

확인표
1. 맥을 잠자기 → 윈도우 노치에 10초쯤 안에 "<맥 이름> 연결 끊김"
2. 맥을 깨움 → 와이파이가 붙은 뒤 몇 초 안에 저절로 "<맥 이름> 연결됨", 마우스가 넘어감
3. 윈도우를 절전했다 깨움 → 맥이 저절로 다시 이어짐
4. 맥 헤라를 10분 동안 뒤에 둠 → 끊기지 않음 (App Nap)
5. 윈도우의 헤라 설정 창을 연 채 맥으로 넘어감 → 키보드가 맥에 들어감
6. 맥의 헤라 설정 창이 앞에 있을 때 넘어감 → 키보드가 그 창에 들어감
7. 맥으로 넘어간 채 윈도우 오른쪽 Alt(한/영)를 한 번 누름 → 맥 입력 소스가 한 번만 바뀜(메뉴 막대 표시). 메모 · 사파리 · 크롬 입력칸에서 모두 확인. 꾹 누르고 있어도 한 번만. 안 바뀌면 윈도우 `%APPDATA%\dev.hera.dock\input.log` 끝에 "보냄 맥 한/영 전환" 이 있는지 봐요. 있으면 맥 쪽, 없으면 윈도우 쪽 문제예요(윈도우 메인은 1.0.5 이상)

## 8. 막혔을 때 리드에게 보낼 것

아래 다섯 가지를 그대로 붙여 보내 주세요. 화면 캡처보다 글이 빨라요.

1. 몇 장 몇 번째 줄에서 막혔는지
2. 명령과 그 출력의 마지막 40줄 — 빌드라면 `npx tauri build ... 2>&1 | tee ~/hera-build.log` 로 다시 돌리고 `tail -40 ~/hera-build.log`
3. 판 번호: `sw_vers -productVersion; uname -m; rustc -V; node -v; git -C ~/src/hera log --oneline -1`
4. 켠 뒤 문제라면 앱 기록: `ls ~/Library/Application\ Support/dev.hera.dock/*.log` 와 그 파일들의 끝 20줄(`tail -20`)
5. 권한 문제라면 시스템 설정 › 개인정보 보호 및 보안에서 헤라가 어느 목록에 켜져 있는지

자주 막히는 곳
- `xcrun: error: invalid active developer path` → `xcode-select --install` 을 다시
- `npm ci` 가 lock 파일 오류 → `git status` 로 바뀐 파일이 없는지 보고, 있으면 `git checkout -- package-lock.json`
- `rustc` 판이 다름 → `rustup default 1.95.0`
- 처음 열 때 "확인할 수 없는 개발자" → 5장의 "그래도 열기"
