"""AppHandle 참조 수 경합 시험 (1.0.3 — 0.3.x · 1.0.2 힙 손상 0xc0000374).

tauri 의 AppHandle 안에 tao 이벤트 루프 실행기의 참조 수가 있다. 1.0.2 까지는 Rc 라, 비콘 스레드가 설정 저장소를 열 때마다
(app.store → AppHandle 복제 · 해제) 메인 스레드와 동시에 그 수를 고쳐 쓰다 어긋나 힙이 깨졌다. 1.0.3 은 vendor/tao 에서 Arc.

시험판(--sim, 숨은 데스크톱)에서 여러 스레드가 store_stress 를 돌리고 메인 스레드도 같은 수를 바쁘게 건드린다.
  고치기 전(tao 의 Rc): 3초 안에 죽는다 (디버그 판은 rc.rs 의 검사가 crash.log 에 남김)
  고친 뒤(Arc):          끝까지 산다

  python rc_race_check.py <시험판 exe> [초=60] [스레드=8] [old|new] [store|clone|win|emit] [pause_us=0]
  old = 1.0.2 처럼 부를 때마다 store() (AppHandle 복제), new = 1.0.3 의 HeraStore(복제 없음)
"""
import os
import sys
import time

sys.stdout.reconfigure(encoding="utf-8", errors="replace")
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import sim  # noqa: E402
import link_sleep_check as L  # noqa: E402

exe = sys.argv[1]
secs, threads = (int(sys.argv[2]) if len(sys.argv) > 2 else 60), (int(sys.argv[3]) if len(sys.argv) > 3 else 8)
path, kind = (sys.argv[4] if len(sys.argv) > 4 else "old"), (sys.argv[5] if len(sys.argv) > 5 else "store")
pause = int(sys.argv[6]) if len(sys.argv) > 6 else 0
assert not sim.sim_running(), "시험판이 이미 떠 있어요"
sim.u32.CreateDesktopW(sim.DESK, None, None, 0, 0x10000000, None)
cr = os.path.join(sim.DATA, "crash.log")
c0 = os.path.getsize(cr) if os.path.exists(cr) else 0
pid, c = L.start(exe)
c("store_stress", n=10**12, threads=threads, old=path == "old", kind=kind, main=True, pause_us=pause)
t, last, alive = time.time(), 0, True
while time.time() - t < secs:
    time.sleep(3)
    try:
        last = c("store_stress")
    except Exception as e:
        alive = False
        print(f"죽음 {round(time.time() - t)}초 · {last}번 ({type(e).__name__})")
        break
if alive:
    print(f"살아 있음 {round(time.time() - t)}초 · {last}번")
    L.stop(c)
if os.path.exists(cr) and os.path.getsize(cr) > c0:
    print("crash.log:", open(cr, encoding="utf-8", errors="replace").read()[c0:][-400:])
print("남은 시험판", sim.sim_running())
sys.exit(0 if alive else 1)
