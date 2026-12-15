# 쉬는 동안 메모리 + 노치 20번 열고 닫은 뒤 늘어난 것 (시험판 · 숨은 데스크톱 · 가짜 커서)
#   python mem_check.py <시험판 exe> [--ara] [--rounds=N]   (N 번 × 20번 열고 닫기)     --ara: 떠 있는 ARA 헤라 엔진(0.2, --managed=ara)도 같은 방법으로 같은 때에 읽음(읽기만)
# 잼 = hera.exe 와 그 아래 프로세스(WebView2 전부)의 전용 메모리 합. 기준(계획서 W4): 0.2 배포판 이하 · 20번 뒤 +10MB 이내
import sys as _sys; _sys.stdout.reconfigure(encoding="utf-8", errors="replace")  # 이 PC 콘솔은 cp949
import json, os, subprocess, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import sim


def procs_now():
    ps = "Get-CimInstance Win32_Process | Select ProcessId,ParentProcessId,Name,WorkingSetSize,PrivatePageCount,CommandLine | ConvertTo-Json -Compress"
    return json.loads(subprocess.run(["powershell", "-NoProfile", "-Command", ps], capture_output=True, text=True).stdout)


def ara_pid(procs):
    return next((x["ProcessId"] for x in procs if x["Name"] == "hera.exe" and "--managed=ara" in (x["CommandLine"] or "")), None)


def tree_mem(root, procs=None):
    procs = procs or procs_now()
    tree, todo = set(), [root]
    while todo:
        p = todo.pop(); tree.add(p)
        todo += [x["ProcessId"] for x in procs if x["ParentProcessId"] == p and x["ProcessId"] not in tree]
    mine = [x for x in procs if x["ProcessId"] in tree and x["Name"] != "conhost.exe"]
    return sum(x["PrivatePageCount"] for x in mine) / 2**20, sum(x["WorkingSetSize"] for x in mine) / 2**20, len(mine)


exe = sys.argv[1]
ara = "--ara" in sys.argv


def ara_line(when):
    if ara:
        ps = procs_now(); a = ara_pid(ps)
        if a:
            p, w, n = tree_mem(a, ps)
            print(f"  ARA 헤라 엔진 0.2 (pid {a}) {when}: 전용 {p:.1f}MB · 작업 집합 {w:.1f}MB · 프로세스 {n}개", flush=True)
        else:
            print("  ARA 헤라 엔진이 안 떠 있어요", flush=True)
sim.u32.CreateDesktopW(sim.DESK, None, None, 0, 0x10000000, None)
eng = os.path.join(sim.DATA, "engine.json"); old = os.path.getmtime(eng) if os.path.exists(eng) else 0
pid = sim.spawn(f'"{exe}" --sim')
while not (os.path.exists(eng) and os.path.getmtime(eng) > old):
    time.sleep(0.3)
time.sleep(2)
c = sim.Ctl()
try:
    c("notch_sim", x=-50000, y=-50000)
    st = None
    while not st:
        st = c("notch_state"); time.sleep(0.2)
    m = next(m for m in st["mons"] if m[3]); cx, top = m[1][0] + m[1][2] / 2, m[1][1] + 1
    # 한 번 열고 닫아 웹뷰가 다 데워진 뒤 쉬게 함 → 기준점
    for y in (top, 900):
        c("notch_sim", x=cx, y=y); time.sleep(1.2)
    time.sleep(20)
    p0, w0, n = tree_mem(pid)
    print(f"쉬는 동안: 전용 {p0:.1f}MB · 작업 집합 {w0:.1f}MB · 프로세스 {n}개", flush=True)
    ara_line("같은 때")
    rounds = next((int(a.split("=")[1]) for a in sys.argv if a.startswith("--rounds=")), 1)  # 여러 번: 늘어남이 멈추나(데워짐) 계속인가(샘)
    for r in range(1, rounds + 1):
        for i in range(20):
            c("notch_sim", x=cx, y=top); time.sleep(0.9)
            if not c("notch_state")["open"]:
                print(f"  {i + 1}번째: 안 열림", flush=True)
            c("notch_sim", x=cx, y=900); time.sleep(1.0)
        time.sleep(20)
        p1, w1, _ = tree_mem(pid)
        print(f"{r * 20}번 열고 닫은 뒤(20초 쉼): 전용 {p1:.1f}MB · 작업 집합 {w1:.1f}MB · 늘어난 전용 {p1 - p0:+.1f}MB", flush=True)
        ara_line("같은 때")
        if r == 1:
            print("PASS" if p1 - p0 <= 10 else "FAIL", "20번 뒤 +10MB 이내", flush=True)
finally:
    c("quit")
