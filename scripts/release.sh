#!/usr/bin/env bash
# Hera 출시: 서명한 설치 파일 + latest.json (자동 업데이트 피드) 을 만든다.
#   bash scripts/release.sh            (판 번호는 src-tauri/tauri.conf.json · Cargo.toml 에서 먼저 올려 둔다)
# 필요한 것 (저장소 밖):
#   ~/.tauri/hera-updater.key          업데이트 서명 비밀키 (잃으면 기존 설치본이 새 판을 못 받는다)
#   $HERA_RELEASE_DIR/update-base.txt  다운로드 폴더 주소 한 줄 (예: http://<사이트>/downloads/hera) — 사내 주소라 저장소에 넣지 않는다
# 결과: $HERA_RELEASE_DIR/Hera_<판>_x64-setup.exe · .sig · latest.json → 사이트 downloads/hera/ 에 그대로 올리면 된다.
set -euo pipefail
cd "$(dirname "$0")/.."
OUT="${HERA_RELEASE_DIR:-/d/AI/hera/release}"
BASE="$(tr -d '\r\n' < "$OUT/update-base.txt")"
V="$(python -c "import json;print(json.load(open('src-tauri/tauri.conf.json',encoding='utf-8'))['version'])")"
export TAURI_SIGNING_PRIVATE_KEY="$(cat "$HOME/.tauri/hera-updater.key")"
export TAURI_SIGNING_PRIVATE_KEY_PASSWORD=""
export HERA_UPDATE_URL="$BASE/latest.json"
T="${CARGO_TARGET_DIR:-src-tauri/target}"   # 여러 작업 폴더가 target 을 같이 쓰면 CARGO_TARGET_DIR 로
# devUrl 은 개발 때만 — 배포판 exe 에 설정째 박히지 않게 빼고 빌드(아래 localhost:5173 0 검사)
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-4}"
for i in 1 2 3; do out=$(nice npx tauri build --config '{"build":{"devUrl":null}}' 2>&1 | tail -4); echo "$out" | tail -2; echo "$out" | grep -q "setup.exe" && break; done
EXE="$T/release/bundle/nsis/Hera_${V}_x64-setup.exe"
[ -f "$EXE.sig" ] || { echo "서명 파일이 없어요: $EXE.sig"; exit 1; }
# 배포 전 바이트 검사 — 하나라도 어긋나면 내보내지 않는다
JS="$(ls dist/assets/*.js | head -1 | xargs basename)"
count() { LC_ALL=C grep -a -o -i "$1" "$2" | wc -l; }
[ "$(count "/assets/$JS" "$T/release/hera.exe")" -gt 0 ] || { echo "hera.exe 안에 /assets/$JS 가 없어요 — 개발판(devUrl)이에요"; exit 1; }
[ "$(count "localhost:5173" "$T/release/hera.exe")" -eq 0 ] || { echo "hera.exe 안에 localhost:5173 이 있어요 — 개발판이에요"; exit 1; }
NSI="$T/release/nsis/x64/installer.nsi"
[ -f "$NSI" ] || { echo "installer.nsi 를 못 찾았어요: $NSI"; exit 1; }
for f in "$NSI" "$T/release/hera.exe"; do
  [ "$(count powershell "$f")" -eq 0 ] || { echo "$f 에 powershell 이 있어요 — Sophos 가 설치를 막아요"; exit 1; }
done
echo "검사 통과: /assets 있음 · localhost:5173 0 · powershell 0 (installer.nsi · hera.exe)"
cp "$EXE" "$EXE.sig" "$OUT/"
python - "$OUT" "$V" "$BASE" <<'PY'
import json, sys, datetime, os
out, v, base = sys.argv[1:4]
name = f"Hera_{v}_x64-setup.exe"
sig = open(os.path.join(out, name + ".sig"), encoding="utf-8").read().strip()
feed = {"version": v, "notes": f"Hera {v}", "pub_date": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "platforms": {"windows-x86_64": {"signature": sig, "url": f"{base}/{name}"}}}
json.dump(feed, open(os.path.join(out, "latest.json"), "w", encoding="utf-8"), indent=2)
print("latest.json", v, f"{base}/{name}")
PY
sha256sum "$OUT/Hera_${V}_x64-setup.exe"
