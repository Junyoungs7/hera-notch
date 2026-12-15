# 헤라 자료 백업 되돌리기 (사용자가 직접 돌림): 떠 있는 헤라 엔진을 quit 로 끄고 → 지금 자료 폴더는 이름만 바꿔 남기고 → 백업을 제자리로 복사.
#   python D:/AI/hera-notch/scripts/restore-hera-backup.py <백업 폴더 이름>        예) dev.hera.dock-backup-1214
# 지우는 것은 없다(지금 폴더 = dev.hera.dock-before-restore-<시각>). ARA 는 헤라가 하나도 없으면 몇 초 안에 엔진을 다시 띄우므로 끄자마자 바로 바꾼다.
# --id dev.hera.notchsim : 시험판 자료로 시험할 때만
import sys as _sys; _sys.stdout.reconfigure(encoding="utf-8", errors="replace"); _sys.stderr.reconfigure(encoding="utf-8", errors="replace")  # 이 PC 콘솔은 cp949
import ctypes, json, os, shutil, socket, sys, time

args = [a for a in sys.argv[1:] if not a.startswith("--id")]
ident = next((a.split("=", 1)[1] for a in sys.argv[1:] if a.startswith("--id=")), "dev.hera.dock")
if len(args) != 1:
    sys.exit("백업 폴더 이름을 하나 주세요. 예) python restore-hera-backup.py dev.hera.dock-backup-1214")
root = os.environ["APPDATA"]
cur, bak = os.path.join(root, ident), os.path.join(root, args[0])
if not os.path.isfile(os.path.join(bak, "hera.json")):
    sys.exit(f"백업이 아니에요(hera.json 없음): {bak}")

k32 = ctypes.WinDLL("kernel32")
k32.OpenProcess.restype = ctypes.c_void_p
k32.WaitForSingleObject.argtypes = [ctypes.c_void_p, ctypes.c_uint32]
k32.CloseHandle.argtypes = [ctypes.c_void_p]


def alive(pid, ms=0):
    h = k32.OpenProcess(0x00100000, False, pid)  # SYNCHRONIZE
    if not h:
        return False
    r = k32.WaitForSingleObject(h, ms) == 0x102  # WAIT_TIMEOUT = 아직 돎
    k32.CloseHandle(h)
    return r


try:
    e = json.load(open(os.path.join(cur, "engine.json"), encoding="utf-8"))
except Exception:
    e = None
if e and alive(e["pid"]):
    print(f"헤라 엔진 끄는 중 (pid {e['pid']}, {e.get('source', '?')})…", flush=True)
    with socket.create_connection(("127.0.0.1", e["port"]), timeout=3) as s:
        s.sendall((json.dumps({"token": e["token"]}) + "\n" + json.dumps({"id": 1, "cmd": "quit"}) + "\n").encode())
        time.sleep(0.5)
    if alive(e["pid"], 8000):
        sys.exit("헤라가 8초 안에 안 꺼졌어요 — 아무것도 바꾸지 않았어요. 트레이에서 헤라를 끝낸 뒤 다시 돌려 주세요")
keep = f"{cur}-before-restore-{time.strftime('%Y%m%d-%H%M%S')}"
for i in range(20):  # 꺼진 직후엔 파일이 잠깐 잡혀 있을 수 있다
    try:
        os.rename(cur, keep)
        break
    except FileNotFoundError:
        keep = None
        break
    except OSError:
        time.sleep(0.25)
else:
    sys.exit(f"{cur} 를 옮기지 못했어요(다른 프로그램이 쓰는 중) — 아무것도 바꾸지 않았어요")
shutil.copytree(bak, cur)
print(f"되돌림: {bak} → {cur}", flush=True)
if keep:
    print(f"바꾸기 전 자료는 지우지 않고 남겨 뒀어요: {keep}", flush=True)
print("헤라를 다시 켜 주세요(ARA 를 쓰면 ARA 가 곧 다시 띄워요)", flush=True)
