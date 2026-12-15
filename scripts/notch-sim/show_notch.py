# 사용자가 직접 보는 실제 노치(시험판): 보이는 화면에 시험판을 띄워 노치를 8초 열고 → 닫고 → 복사 알림 3초 → 꺼짐.
#   python D:/AI/hera-notch/scripts/notch-sim/show_notch.py [exe]
# 커서는 가짜(제어 통로 notch_sim)라 진짜 마우스 · 포커스 · 클립보드는 안 건드림. 트레이 아이콘 없음(시험판).
# 시험판은 자료가 따로(%APPDATA%\dev.hera.notchsim)라 쓰고 있는 헤라와 안 섞임. 끝은 quit 으로.
import sys as _sys; _sys.stdout.reconfigure(encoding="utf-8", errors="replace"); _sys.stderr.reconfigure(encoding="utf-8", errors="replace")  # 이 PC 콘솔은 cp949
import ctypes, os, subprocess, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from sim import DATA, Ctl, sim_running, probe, windows_of, u32, k32
import json

exe = sys.argv[1] if len(sys.argv) > 1 else r"D:\AI\hera-island\src-tauri\target\debug\hera.exe"
eng = os.path.join(DATA, "engine.json")
old = os.path.getmtime(eng) if os.path.exists(eng) else 0
if sim_running():
    sys.exit(f"시험판이 이미 떠 있어요 (PID {sim_running()}) — 다른 시험이 끝난 뒤 다시 돌려 주세요")
p = subprocess.Popen([exe, "--sim", "--show"], creationflags=0x08000000)  # CREATE_NO_WINDOW
print("시험판 켜는 중… (처음이면 1분쯤 걸려요)", flush=True)
t0 = time.time()
while not (os.path.exists(eng) and os.path.getmtime(eng) > old):
    if p.poll() is not None or time.time() - t0 > 120:
        sys.exit(f"시험판이 안 켜졌어요 (exit {p.poll()})")
    time.sleep(0.3)
time.sleep(1)
c = Ctl()
try:
    c("notch_sim", x=-50000, y=-50000)  # 가짜 커서를 멀리 — 진짜 커서는 안 씀
    st = None
    for _ in range(100):
        st = c("notch_state")
        if st:
            break
        time.sleep(0.2)
    m = next(m for m in st["mons"] if m[3])  # (이름, [x, y, w, h], 배율, 주 모니터)
    x0, y0, w = m[1][0], m[1][1], m[1][2]
    c("notch_set", place="top")
    c("notch_sim", x=x0 + w / 2, y=y0 + 1)  # 주 모니터 위 가운데에 머묾 → 열림
    print("1) 노치 판 8초 (뒤가 살짝 비치는지 봐 주세요)", flush=True)
    time.sleep(1.5)
    st = c("notch_state")
    print("   열림" if st["open"] else "   안 열림 (알려 주세요)", st["win"], flush=True)
    # 화면에 실제로 보일 조건 (캡처 없이 창 속성만): 보임 · 자리 · 영역 상자 · DWM 가림 · 겹친 창 알파 + 위에 덮인 창
    u32.GetThreadDesktop.argtypes, u32.GetThreadDesktop.restype = [ctypes.c_uint32], ctypes.c_void_p
    wins = windows_of(u32.GetThreadDesktop(k32.GetCurrentThreadId()))  # 위 → 아래 z 순서
    mine = [i for i, (h, pp, vis, r) in enumerate(wins) if pp == p.pid and vis and r == st["win"]]
    for i in mine:
        print("   창 속성", json.dumps(probe(wins[i][0]), ensure_ascii=False), flush=True)
        x, y, ww, hh = st["win"]
        over = [(r, pp) for h, pp, vis, r in wins[:i] if vis and r[0] < x + ww and x < r[0] + r[2] and r[1] < y + hh and y < r[1] + r[3]]
        print("   위에 겹친 보이는 창", len(over), over[:5], flush=True)
    if not mine:
        print("   노치 창을 못 찾았어요", flush=True)
    time.sleep(7)
    c("notch_sim", x=x0 + w / 2, y=y0 + 600)  # 떠남 → 닫힘
    time.sleep(1.5)
    c("notch_alert", kind="copy", title="MAC-MINI에서 복사했어요", sub="글자 12자")
    print("2) 복사 알림 3초", flush=True)
    time.sleep(1)
    print("   열림" if c("notch_state")["open"] else "   안 열림 (알려 주세요)", flush=True)
    time.sleep(3.5)
    st = c("notch_state")
    print("창", st["win"], "열림" if st["open"] else "닫힘", flush=True)
finally:
    try:
        c("quit")
    except Exception:
        pass
    p.wait(15)
    print("끝 — 시험판 꺼짐", flush=True)
