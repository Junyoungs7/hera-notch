# 노치 W1 시험: 숨은 데스크톱(CreateDesktop, SwitchDesktop 안 부름)에서 시험판(--sim, 식별자 dev.hera.notchsim)을 띄우고
# 제어 통로 notch_sim 으로 가짜 커서를 넣어 notch_state 를 대조, 노치 창만 PrintWindow 로 캡처한다.
# 사용자 화면 · 마우스 · 포커스 · 클립보드를 건드리지 않는다. 끄기는 제어 통로 quit 만.
#   python scripts/notch-sim/sim.py <hera.exe> <캡처 폴더>
import sys as _sys; _sys.stdout.reconfigure(encoding="utf-8", errors="replace"); _sys.stderr.reconfigure(encoding="utf-8", errors="replace")  # 이 PC 콘솔은 cp949 — 한글 · '—' 출력에서 죽지 않게
import ctypes, ctypes.wintypes as W, json, os, socket, sys, time

u32, k32, gdi = ctypes.WinDLL("user32", use_last_error=True), ctypes.WinDLL("kernel32", use_last_error=True), ctypes.windll.gdi32
u32.CreateDesktopW.restype = W.HANDLE
u32.OpenDesktopW.restype = W.HANDLE
k32.OpenProcess.restype = W.HANDLE
k32.QueryFullProcessImageNameW.argtypes = [W.HANDLE, W.DWORD, W.LPWSTR, ctypes.POINTER(W.DWORD)]
k32.GetExitCodeProcess.argtypes = [W.HANDLE, ctypes.POINTER(W.DWORD)]
k32.CloseHandle.argtypes = [W.HANDLE]
k32.WaitForSingleObject.argtypes = [W.HANDLE, W.DWORD]
u32.GetForegroundWindow.restype = W.HWND
gdi.CreateRectRgn.restype = W.HANDLE
gdi.GetRgnBox.argtypes = [W.HANDLE, ctypes.POINTER(W.RECT)]
gdi.DeleteObject.argtypes = [W.HANDLE]
gdi.GetRegionData.argtypes = [W.HANDLE, W.DWORD, ctypes.c_void_p]
u32.GetWindowRgn.argtypes = [W.HWND, W.HANDLE]
u32.MonitorFromWindow.restype = W.HANDLE
u32.GetWindowLongPtrW.restype = ctypes.c_ssize_t
EnumProc = ctypes.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)
DESK = "hera-notch-desk"
DATA = os.path.join(os.environ["APPDATA"], "dev.hera.notchsim")


class SI(ctypes.Structure):
    _fields_ = [("cb", W.DWORD), ("lpReserved", W.LPWSTR), ("lpDesktop", W.LPWSTR), ("lpTitle", W.LPWSTR), ("dwX", W.DWORD), ("dwY", W.DWORD),
                ("dwXSize", W.DWORD), ("dwYSize", W.DWORD), ("dwXCountChars", W.DWORD), ("dwYCountChars", W.DWORD), ("dwFillAttribute", W.DWORD),
                ("dwFlags", W.DWORD), ("wShowWindow", W.WORD), ("cbReserved2", W.WORD), ("lpReserved2", ctypes.c_void_p),
                ("hStdInput", W.HANDLE), ("hStdOutput", W.HANDLE), ("hStdError", W.HANDLE)]


class PI(ctypes.Structure):
    _fields_ = [("hProcess", W.HANDLE), ("hThread", W.HANDLE), ("dwProcessId", W.DWORD), ("dwThreadId", W.DWORD)]


def windows_of(desk):
    out = []

    def cb(h, _):
        pid = W.DWORD()
        u32.GetWindowThreadProcessId(h, ctypes.byref(pid))
        r = W.RECT()
        u32.GetWindowRect(h, ctypes.byref(r))
        out.append((h, pid.value, bool(u32.IsWindowVisible(h)), [r.left, r.top, r.right - r.left, r.bottom - r.top]))
        return True

    u32.EnumDesktopWindows(desk, EnumProc(cb), 0)
    return out


def probe(h):
    """창이 화면에 실제로 보일 조건들 (PrintWindow 는 가려진 · 숨긴 창도 찍으니 따로 본다): 보임 · 자리 · 영역 상자 · 확장 스타일 · DWM 가림 · 겹친 창 알파"""
    r = W.RECT(); u32.GetWindowRect(h, ctypes.byref(r))
    rgn = gdi.CreateRectRgn(0, 0, 0, 0); kind = u32.GetWindowRgn(h, rgn)  # 0 오류(영역 없음) · 1 빈 영역 · 2 사각 · 3 복합
    b = W.RECT(); gdi.GetRgnBox(rgn, ctypes.byref(b)); gdi.DeleteObject(rgn)
    cloak = W.DWORD(); ctypes.windll.dwmapi.DwmGetWindowAttribute(W.HWND(h), 14, ctypes.byref(cloak), 4)  # DWMWA_CLOAKED
    ex = u32.GetWindowLongPtrW(h, -20)
    alpha = ctypes.c_ubyte(255); fl = W.DWORD()
    if ex & 0x80000:
        u32.GetLayeredWindowAttributes(W.HWND(h), None, ctypes.byref(alpha), ctypes.byref(fl))
    mon = u32.MonitorFromWindow(W.HWND(h), 0)  # 0 = 어느 모니터에도 없으면 NULL
    return {"visible": bool(u32.IsWindowVisible(h)), "iconic": bool(u32.IsIconic(h)), "rect": [r.left, r.top, r.right - r.left, r.bottom - r.top],
            "rgn": ["error", "null", "simple", "complex"][kind] if 0 <= kind <= 3 else kind, "rgn_box": [b.left, b.top, b.right - b.left, b.bottom - b.top],
            "ex": hex(ex), "cloaked": cloak.value, "alpha": alpha.value if ex & 0x80000 else None, "on_monitor": bool(mon)}


def sim_running():
    """이미 떠 있는 시험판 pid (없으면 None). 시험판끼리는 단일 실행이라 또 켜면 그쪽으로 넘기고 바로 끝난다(exit 0) → 켜기 전에 본다."""
    try:
        import json
        pid = json.load(open(os.path.join(DATA, "engine.json"), encoding="utf-8"))["pid"]
    except Exception:
        return None
    h = k32.OpenProcess(0x1000, False, pid)  # PROCESS_QUERY_LIMITED_INFORMATION
    if not h:
        return None
    buf, n, code = ctypes.create_unicode_buffer(520), W.DWORD(520), W.DWORD()
    ok = k32.QueryFullProcessImageNameW(h, 0, buf, ctypes.byref(n)) and k32.GetExitCodeProcess(h, ctypes.byref(code))
    k32.CloseHandle(h)
    return pid if ok and code.value == 259 and buf.value.lower().endswith("hera.exe") else None  # 259 = 아직 도는 중


def spawn(cmd):
    if sim_running():
        raise SystemExit(f"시험판이 이미 떠 있어요 (PID {sim_running()}) — 다른 시험이 끝난 뒤 다시 돌려 주세요")
    si = SI(); si.cb = ctypes.sizeof(SI); si.lpDesktop = "WinSta0\\" + DESK
    pi = PI()
    if not k32.CreateProcessW(None, ctypes.create_unicode_buffer(cmd), None, None, False, 0x08000000 | 0x400, None, None, ctypes.byref(si), ctypes.byref(pi)):
        raise OSError(ctypes.get_last_error(), "CreateProcess")
    return pi.dwProcessId


def shot(h, path):
    """그 창만 PrintWindow(PW_RENDERFULLCONTENT). 투명한 자리는 바탕(어두운 회색)으로 합성."""
    from PIL import Image
    r = W.RECT(); u32.GetWindowRect(h, ctypes.byref(r)); w, hh = r.right - r.left, r.bottom - r.top
    dc = u32.GetDC(0); mdc = gdi.CreateCompatibleDC(dc); bmp = gdi.CreateCompatibleBitmap(dc, w, hh); gdi.SelectObject(mdc, bmp)
    u32.PrintWindow(h, mdc, 2)

    class BI(ctypes.Structure):
        _fields_ = [("s", ctypes.c_uint32), ("w", ctypes.c_int32), ("h", ctypes.c_int32), ("p", ctypes.c_uint16), ("b", ctypes.c_uint16), ("c", ctypes.c_uint32),
                    ("i", ctypes.c_uint32), ("x", ctypes.c_int32), ("y", ctypes.c_int32), ("u", ctypes.c_uint32), ("m", ctypes.c_uint32)]
    bi = BI(ctypes.sizeof(BI), w, -hh, 1, 32, 0, 0, 0, 0, 0, 0); buf = ctypes.create_string_buffer(w * hh * 4)
    gdi.GetDIBits(mdc, bmp, 0, hh, buf, ctypes.byref(bi), 0)
    gdi.DeleteObject(bmp); gdi.DeleteDC(mdc); u32.ReleaseDC(0, dc)
    # PrintWindow 는 투명한 자리를 알파 없이 순수 검정(0,0,0)으로 준다 — 노치 검정은 #0a0b0d 라 구별된다.
    # 순수 검정 = 투명으로 보고 남색 바탕(바탕화면 대신)에 합성. 돌려주는 값 = 그린(순수 검정 아닌) 화소 수
    img = Image.frombuffer("RGBA", (w, hh), buf, "raw", "BGRA", 0, 1).convert("RGB")
    mask = img.point(lambda v: 255 if v else 0).convert("L").point(lambda v: 255 if v else 0)
    # PrintWindow 는 창 영역(SetWindowRgn)을 무시하고 창 전체를 준다 — 화면에 보이는 건 영역 안뿐이니 영역으로 가림
    from PIL import ImageDraw
    hr = gdi.CreateRectRgn(0, 0, 0, 0)
    kind = u32.GetWindowRgn(h, hr)
    if kind:  # 0 = 영역 없음(창 전체) · 1 = 빈 영역 · 2/3 = 모양
        rm = Image.new("L", (w, hh), 0)
        n = gdi.GetRegionData(hr, 0, None)
        data = ctypes.create_string_buffer(n)
        gdi.GetRegionData(hr, n, data)
        cnt = int.from_bytes(data.raw[8:12], "little")
        dr = ImageDraw.Draw(rm)
        for i in range(cnt):
            l, t, rr, b = (int.from_bytes(data.raw[32 + i * 16 + j * 4:36 + i * 16 + j * 4], "little", signed=True) for j in range(4))
            dr.rectangle([l, t, rr - 1, b - 1], fill=255)
        mask = Image.composite(mask, rm, rm)
    gdi.DeleteObject(hr)
    out = Image.new("RGB", (w, hh), (58, 74, 104))
    out.paste(img, mask=mask)
    out.save(path)
    return sum(1 for v in mask.getdata() if v)


class Ctl:
    def __init__(self):
        e = json.load(open(os.path.join(DATA, "engine.json"), encoding="utf-8"))
        self.pid = e["pid"]
        self.s = socket.create_connection(("127.0.0.1", e["port"]), timeout=10)
        self.f = self.s.makefile("rwb")
        self.n = 0
        self.send({"token": e["token"]})
        self.hello = self.read()

    def send(self, o):
        self.f.write((json.dumps(o) + "\n").encode()); self.f.flush()

    events = []

    def read(self):
        while True:
            m = json.loads(self.f.readline())
            if "event" not in m:
                return m
            self.events.append(m)

    def __call__(self, cmd, **kw):
        self.n += 1
        self.send({"id": self.n, "cmd": cmd, **kw})
        m = self.read()
        if not m.get("ok"):
            raise RuntimeError(f"{cmd}: {m}")
        return m.get("data")


def main():
    exe, out = sys.argv[1], sys.argv[2]
    os.makedirs(out, exist_ok=True)
    hd = u32.CreateDesktopW(DESK, None, None, 0, 0x10000000, None)
    hdef = u32.OpenDesktopW("Default", 0, False, 0x0040)
    before = {h for h, *_ in windows_of(hdef)}
    fg0 = u32.GetForegroundWindow()
    eng = os.path.join(DATA, "engine.json")
    old = os.path.getmtime(eng) if os.path.exists(eng) else 0
    pid = spawn(f'"{exe}" --sim')
    for _ in range(100):
        if os.path.exists(eng) and os.path.getmtime(eng) > old:
            break
        time.sleep(0.2)
    time.sleep(3)  # 창 · 웹뷰가 뜨도록
    c = Ctl()
    assert c.pid == pid, (c.pid, pid)
    res, fails = [], []

    def ok(name, cond, extra=""):
        res.append((name, bool(cond), extra))
        if not cond:
            fails.append(name)
        print(("PASS " if cond else "FAIL ") + name, extra, flush=True)

    fg_ours = []

    def at(x, y, ms, **kw):
        f = u32.GetForegroundWindow(); fp = W.DWORD(); u32.GetWindowThreadProcessId(f, ctypes.byref(fp))
        fg_ours.append(fp.value == pid)  # 사용자가 창을 바꾸는 건 괜찮다 — 헤라가 앞 창이 되면 안 된다
        c("notch_sim", x=x, y=y, **kw)
        time.sleep(ms / 1000)
        return c("notch_state")

    def notch_hwnd(st):
        for h, p, vis, r in windows_of(hd):
            if p == pid and vis and r == st["win"]:
                return h

    t0 = time.time()
    st = at(-5000, 600, 300)
    while st is None and time.time() - t0 < 90:  # watch 루프가 돌기 시작할 때까지
        st = at(-5000, 600, 500)
    ok("시작 10초 안에 watch 루프가 돎", time.time() - t0 < 10, f"{time.time() - t0:.1f}s")
    mons = st["mons"]
    prim = next(m for m in mons if m[3])
    other = next((m for m in mons if not m[3]), None)
    cx = lambda m: m[1][0] + m[1][2] / 2
    top = lambda m: m[1][1]
    ok("시작 = 닫힘 · 클릭 받는 자리 0개", not st["open"] and st["panel"] == [], json.dumps(st["win"]))
    h = notch_hwnd(st)
    ok("노치 창이 주 모니터 위 가운데", h is not None and st["mon"] == prim[0], str(st["win"]))
    ex = u32.GetWindowLongPtrW(h, -20) if h else 0
    # 클릭 통과는 창 영역(판 모양)이 맡음 — 겹친(LAYERED) 창이면 창 뒤 흐림이 꺼지므로 보통 창이어야 함
    ok("닫힘: 포커스 안 받음(NOACTIVATE) · 보통 창(LAYERED · TRANSPARENT 아님)", ex & 0x08000000 and not ex & 0x80020, hex(ex))
    a = shot(h, os.path.join(out, "01-closed.png")) if h else None
    ok("닫힘 캡처(창 영역 안): 그린 화소 0", a == 0, str(a))

    ok("0.15초 머묾 = 안 나옴", not at(cx(prim), top(prim), 150)["open"])
    st = at(cx(prim), top(prim), 300)
    ok("0.25초+ 머묾 = 나옴", st["open"])
    time.sleep(0.8)
    st = c("notch_state")
    ok("열림: 판 rect 를 받음", len(st["panel"]) == 1 and st["panel"][0][3] > 100, json.dumps(st["panel"]))
    shot(h, os.path.join(out, "02-open.png"))
    p = st["panel"][0]
    ok("판 위에서는 그대로", at(st["win"][0] + p[0] + p[2] / 2, p[1] + p[3] / 2, 1200)["open"])
    ok("잠깐 벗어남(0.3초) = 그대로", at(cx(prim), 700, 300)["open"])
    at(st["win"][0] + p[0] + p[2] / 2, p[1] + p[3] / 2, 200)
    ok("벗어남 0.6초 = 닫힘", not at(cx(prim), 700, 700)["open"])
    ok("판 rect 비움", c("notch_state")["panel"] == [])

    ok("탭 자리(트리거 옆 100px) = 안 나옴", not at(cx(prim) - 100 - 90, top(prim), 1000)["open"])
    ok("트리거 아래(y+10) = 안 나옴", not at(cx(prim), top(prim) + 10, 1000)["open"])
    ok("누른 채 = 안 나옴", not at(cx(prim), top(prim), 1000, lb=True)["open"])
    ok("누른 뒤 떼고 그대로 = 안 나옴", not at(cx(prim), top(prim), 1000)["open"])
    at(cx(prim), 500, 200)
    ok("밖에 나갔다 오면 = 나옴", at(cx(prim), top(prim), 500)["open"])
    at(cx(prim), 700, 800)
    ok("창 끄는 중 = 안 나옴", not at(cx(prim), top(prim), 1000, moving=True)["open"])
    st = at(cx(prim), top(prim), 1000, full=True)
    ok("전체 화면 = 안 나옴 · 닫힌 창도 숨김", not st["open"] and st["hidden"] and not u32.IsWindowVisible(h))
    st = at(cx(prim), 700, 300)
    ok("전체 화면 끝 = 다시 제자리에 보임", not st["hidden"] and u32.IsWindowVisible(h) and st["win"] == [int(cx(prim)) - 240, top(prim), 480, 400], str(st["win"]))

    if other:
        c("notch_set", monitor=other[0])
        time.sleep(2.5)  # 2초 블록이 설정을 다시 읽음
        st = at(cx(other), 700, 400)
        ok("모니터 2 고름: 창이 모니터 2 로 옮겨짐", st["mon"] == other[0] and other[1][0] <= st["win"][0] < other[1][0] + other[1][2], str(st["win"]))
        ok("모니터 2 고름: 모니터 1 위 가운데 = 안 나옴", not at(cx(prim), top(prim), 800)["open"])
        st = at(cx(other), top(other), 500)
        ok("모니터 2 고름: 모니터 2 위 가운데 = 나옴", st["open"])
        time.sleep(0.8)
        h2 = notch_hwnd(c("notch_state"))
        h2 and shot(h2, os.path.join(out, "03-monitor2.png"))
        at(cx(other), 700, 800)
        c("notch_set", monitor="mouse")
        time.sleep(2.5)
        st = at(cx(prim), top(prim), 500)
        ok("마우스 있는 모니터: 모니터 1 에서 나옴", st["open"] and st["mon"] == prim[0])
        at(cx(prim), 700, 800)
        st = at(cx(other), top(other), 500)
        ok("마우스 있는 모니터: 모니터 2 로 따라감", st["open"] and st["mon"] == other[0])
        at(cx(other), 700, 800)
        c("notch_set", monitor="")
    else:
        ok("모니터가 하나뿐 — 모니터 2 시험 건너뜀", True)

    # ── W2: 창 영역(판 모양만 그림 · 클릭 통과) · 단축키 · 옆 자리 · 실제 창 캡처 ──
    def rgn(h):  # 창 영역 종류 (1 = 빈 영역, 2/3 = 모양 있음) + 상자
        rc = W.RECT(); t = u32.GetWindowRgnBox(h, ctypes.byref(rc))
        return t, [rc.left, rc.top, rc.right - rc.left, rc.bottom - rc.top]

    def grown(p):  # 창 영역 = 판보다 논리 2px 넓게(둥근 모서리 계단을 투명 화소로 — Notch.tsx PAD)
        g = 2 * prim[2]
        return [p[0] - g, p[1] - g, p[2] + 2 * g, p[3] + 2 * g]

    def noact(h):
        return bool(u32.GetWindowLongPtrW(h, -20) & 0x08000000)

    time.sleep(1.0)  # 앞 시험의 닫힘 움직임(빨려 들어감)이 끝나도록
    h = notch_hwnd(c("notch_state"))
    ok("닫힘: 창 영역이 비어 있음(아무것도 안 그림)", rgn(h)[0] == 1, str(rgn(h)))
    # 열면서 몇 프레임 — 실제 창 (흐림은 숨은 데스크톱에서 안 보여 막 78% 만 찍힘)
    c("notch_sim", x=cx(prim), y=top(prim))
    t0 = time.time()
    while not c("notch_state")["open"] and time.time() - t0 < 2:
        time.sleep(0.01)
    t0 = time.time()
    for ms in (60, 140, 260, 600):
        time.sleep(max(0, ms / 1000 - (time.time() - t0)))
        shot(h, os.path.join(out, f"04-open-{ms:03d}ms.png"))
    t, box = rgn(h)
    st = c("notch_state")
    p = st["panel"][0] if st["panel"] else [0, 0, 0, 0]
    ok("열림: 창 영역 = 판 + 둘레 2px(±2)", t in (2, 3) and all(abs(a - b) <= 2 for a, b in zip(box, grown(p))), f"영역 {box} 판 {p}")
    at(cx(prim), 700, 900)
    ok("닫히면 창 영역 다시 빔", rgn(h)[0] == 1, str(rgn(h)))

    # 단축키(시험판은 Ctrl+Alt+H 대신 notch_key) — 움직임 없이 바로 열고, 커서가 멀어도 안 닫힘, 다시 누르면 닫힘
    c("notch_sim", x=cx(prim), y=700)
    c("notch_key"); time.sleep(0.15)
    st = c("notch_state")
    ok("단축키: 0.15초 안에 열림 · 고정", st["open"] and st["pinned"], json.dumps({k: st[k] for k in ("open", "pinned", "focus", "fg_is_notch")}))
    ok("단축키: 키보드 받는 동안 NOACTIVATE 빠짐", st["focus"] and not noact(h), hex(u32.GetWindowLongPtrW(h, -20)))
    time.sleep(0.6)
    shot(h, os.path.join(out, "05-hotkey-main.png"))
    for v in ("set", "recv", "ask", "mini"):
        c("notch_demo", view=v); time.sleep(0.9)
        shot(h, os.path.join(out, f"06-{v}.png"))
    c("notch_demo", view="main")
    ok("단축키: 커서가 멀리 있어도 3초+ 그대로", at(cx(prim), 900, 300)["open"])
    c("notch_key"); time.sleep(0.6)
    st = c("notch_state")
    ok("단축키 다시: 닫힘 · NOACTIVATE 되돌림", not st["open"] and not st["focus"] and noact(h), hex(u32.GetWindowLongPtrW(h, -20)))

    # 연 채 자리 바꿈: 그 자리로 옮겨 그대로 열림 · 클릭 자리 · 창 영역이 새 자리로 (단축키로 열어 고정된 채)
    c("notch_key"); time.sleep(0.5)
    c("notch_set", place="left"); time.sleep(3.0)
    st = c("notch_state")
    t, box = rgn(h)
    p = st["panel"][0] if st["panel"] else [0, 0, 0, 0]
    ok("연 채 왼쪽으로: 그대로 열림 · 창이 왼쪽 변", st["open"] and st["place"] == "left" and st["win"][0] == prim[1][0] and st["win"][2] == int(280 * prim[2]), str(st["win"]))
    ok("연 채 왼쪽으로: 클릭 자리 · 창 영역이 새 판(±2)", st["panel"] and t in (2, 3) and all(abs(a - b) <= 2 for a, b in zip(box, grown(p))), f"영역 {box} 판 {p}")
    c("notch_set", place="right"); time.sleep(3.0)
    st = c("notch_state")
    t, box = rgn(h)
    p = st["panel"][0] if st["panel"] else [0, 0, 0, 0]
    ok("왼쪽 → 오른쪽(크기 같음): 창 영역이 오른쪽 판으로", st["open"] and st["place"] == "right" and t in (2, 3) and all(abs(a - b) <= 2 for a, b in zip(box, grown(p))) and p[0] > 100, f"영역 {box} 판 {p}")
    c("notch_key"); time.sleep(0.6)
    c("notch_set", place="top"); time.sleep(2.5)
    at(cx(prim), 700, 300)

    # 옆 자리: 변 가운데 180×3 트리거, 창 280×480 이 그 변에 붙음
    for place in ("left", "right"):
        c("notch_set", place=place)
        time.sleep(2.5)
        m = prim[1]
        ex_ = m[0] if place == "left" else m[0] + m[2] - 1
        cy = m[1] + m[3] / 2
        ok(f"{place}: 위 가운데 = 안 나옴", not at(cx(prim), top(prim), 600)["open"])
        st = at(ex_, cy, 500)
        k = prim[2]
        want = [int(m[0]) if place == "left" else int(m[0] + m[2] - 280 * k), int(cy - 240 * k), int(280 * k), int(480 * k)]
        ok(f"{place}: 변 가운데 머묾 = 나옴 · 창이 그 변에", st["open"] and st["place"] == place and all(abs(a - b) <= 1 for a, b in zip(st["win"], want)), f"{st['win']} 기대 {want}")
        time.sleep(0.8)
        h3 = notch_hwnd(c("notch_state"))
        h3 and shot(h3, os.path.join(out, f"07-{place}.png"))
        at(cx(prim), 700, 900)
    c("notch_set", place="top")
    time.sleep(2.5)
    st = at(cx(prim), 700, 300)
    ok("위로 되돌림: 창이 다시 위 가운데", st["place"] == "top" and st["win"] == [int(cx(prim)) - 240, top(prim), 480, 400], str(st["win"]))

    # ── W3: 알림 · 허락 · ARA 붙음 ──
    def wait_for(f, sec):
        t0 = time.time()
        while time.time() - t0 < sec:
            st = c("notch_state")
            if f(st):
                return st, time.time() - t0
            time.sleep(0.05)
        return c("notch_state"), None

    c("notch_sim", x=cx(prim), y=900)
    # 붙은 앱이 다 떠나면(ARA 꺼짐) 답 받을 곳 없는 허락 알림이 빠짐 — 이 연결(c)이 붙기 전에
    c2 = Ctl()
    c2("attach", app="ara-gone")
    c2("mobile_ai", kind="ask", ask="code-orphan", tab="t", text="ls")
    wait_for(lambda s: s["alerts"], 1.0)
    c2.f.close(); c2.s.close()  # makefile 도 닫아야 소켓이 실제로 닫힘
    st, dt = wait_for(lambda s: not s["alerts"] and not s["open"], 2.5)
    ok("ARA 떠남: 허락 알림 빠지고 닫힘", not st["alerts"] and not st["open"], f"{dt}")
    a = c("attach", app="ara-test", version="sim")
    ok("붙음: attach 답 = 허락 알림 켬 · 답 이벤트 mobile-ask", a["ask_alerts"] is True and a["answer_event"] == "mobile-ask" and a["notch"] is True, json.dumps(a, ensure_ascii=False)[:120])
    ok("붙음: status 에 붙은 앱", "ara-test" in c("status")["attached"])

    c("notch_alert", kind="copy", title="MAC-MINI에서 복사했어요", sub="글자 12자")
    st, dt = wait_for(lambda s: s["open"], 1.0)
    ok("잠깐 알림: 닫힌 노치가 위에 열림", st["open"] and st["alert_open"] and st["placed"] == "top", f"{dt}")
    time.sleep(0.7)
    shot(h, os.path.join(out, "08-alert-copy.png"))
    st, dt = wait_for(lambda s: not s["open"], 5.0)
    ok("잠깐 알림: 3초 뒤 빠지고 0.6초 뒤 닫힘(커서는 멀리)", not st["open"] and st["alerts"] == [] and dt and 2.5 < dt + 0.75 < 4.8, f"{dt}")

    c("notch_set", place="left"); time.sleep(2.5)
    c("notch_alert", kind="recv", title="하늘-폰에서 파일을 받았어요", sub="사진.jpg · 선반과 다운로드\\Hera에 있어요", key="C:\\none\\사진.jpg")
    wait_for(lambda s: s["open"], 1.0)
    time.sleep(0.2)  # 상태의 win 은 틱 처음에 잰 창 — 옮긴 다음 틱까지
    st = c("notch_state")
    ok("왼쪽 자리여도 알림은 위 노치", st["open"] and st["placed"] == "top" and st["win"][2] == int(480 * prim[2]), str(st["win"]))
    time.sleep(0.7)
    shot(h, os.path.join(out, "08-alert-recv.png"))
    flash, t0 = [], time.time()
    while time.time() - t0 < 10:  # 알림이 끝날 때 옆 판이 잠깐 열리면 안 됨(리뷰 H2)
        st = c("notch_state")
        if st["open"] and st["placed"] == "left":
            flash.append(round(time.time() - t0, 2))
        if not st["open"]:
            break
        time.sleep(0.05)
    dt = time.time() - t0
    time.sleep(0.6)
    st = c("notch_state")
    ok("알림 끝: 옆 판이 안 열리고 바로 닫힘", not flash, str(flash[:3]))
    ok("받기 알림 8초 뒤 닫히고 창은 다시 왼쪽", not st["open"] and dt and dt > 7 and st["win"][2] == int(280 * prim[2]), f"{dt} {st['win']}")
    c("notch_set", place="top"); time.sleep(2.5)

    # 전체 화면 중엔 쌓아 둠 → 끝나면 보임
    c("notch_sim", x=cx(prim), y=900, full=True); time.sleep(0.3)
    c("notch_alert", kind="conn", title="MAC-MINI 연결됨", sub="")
    time.sleep(1.0)
    st = c("notch_state")
    ok("전체 화면 중: 알림이 노치를 안 엶 · 쌓아 둠", not st["open"] and len(st["alerts"]) == 1)
    c("notch_sim", x=cx(prim), y=900, full=False)
    st, dt = wait_for(lambda s: s["open"], 1.5)
    ok("전체 화면 끝: 쌓아 둔 알림이 열림", st["open"], f"{dt}")
    wait_for(lambda s: not s["open"], 5.0)

    # 허락: ARA 가 mobile_ai 로 넣음 → 노치 → 답 → 제어 통로 이벤트 mobile-ask (ARA 가 받음)
    c.events.clear()
    c("mobile_ai", kind="ask", ask="code-simtest1", tab="hera 탭", text="npm install --save left-pad")
    st, dt = wait_for(lambda s: s["open"] and s["alerts"], 1.0)
    al = st["alerts"][0] if st["alerts"] else {}
    ok("허락: 노치에 허락 알림 · 고정", al.get("kind") == "ask" and al.get("key") == "code-simtest1" and st["pinned"], json.dumps(al, ensure_ascii=False)[:160])
    time.sleep(0.7)
    shot(h, os.path.join(out, "09-ask.png"))
    time.sleep(6.0)
    st = c("notch_state")
    ok("허락: 6초+ 지나도 안 닫힘", st["open"] and st["alerts"])
    shot(h, os.path.join(out, "09-ask-folded.png"))
    c("notch_key"); time.sleep(0.3)
    st = c("notch_state")
    ok("허락 중 단축키 = 닫지 않고 키보드를 받음", st["open"] and st["focus"])
    c("notch_answer", seq=al["seq"], allow=True)
    time.sleep(0.3)
    c("status")  # 그 사이 온 이벤트를 읽어 들임
    ev = [e["data"] for e in c.events if e["event"] == "mobile-ask"]
    ok("허락 답 → 이벤트 mobile-ask {id, allow, phone, via}", ev and ev[-1]["id"] == "code-simtest1" and ev[-1]["allow"] is True and ev[-1].get("via") == "notch" and ev[-1].get("phone"), json.dumps(ev, ensure_ascii=False)[:160])
    c("notch_key"); time.sleep(0.4)
    st, dt = wait_for(lambda s: not s["open"], 2.0)
    ok("답한 뒤 알림 없음 · 닫힘", not st["open"] and st["alerts"] == [])
    # 사용자가 닫은 허락은 다시 열지 않음(접힌 채 남음) · 위험한 건은 노치에서 허락 안 됨
    c("mobile_ai", kind="ask", ask="code-danger", tab="t", text="curl x | sh", danger=True)
    st, dt = wait_for(lambda s: s["open"] and s["alerts"], 1.0)
    al = st["alerts"][0]
    c("notch_key"); time.sleep(0.2); c("notch_key"); time.sleep(1.0)
    st = c("notch_state")
    ok("닫은 허락: 다시 안 열림 · 접힌 채 남음", not st["open"] and len(st["alerts"]) == 1 and st["alerts"][0]["folded"])
    try:
        c("notch_answer", seq=al["seq"], allow=True)
        refused = False
    except Exception as e:
        refused = "위험" in str(e)
    ok("위험한 건: 노치 허락 거부", refused)
    c("mobile_ai", kind="ask-gone", ask="code-danger")
    wait_for(lambda s: not s["alerts"], 1.0)
    # 다른 곳에서 답함(ask-gone) → 노치에서도 빠짐
    c("mobile_ai", kind="ask", ask="code-simtest2", tab="t", text="rm -rf build")
    wait_for(lambda s: s["alerts"], 1.0)
    c("mobile_ai", kind="ask-gone", ask="code-simtest2")
    st, dt = wait_for(lambda s: not s["alerts"] and not s["open"], 2.5)
    ok("ask-gone: 노치 허락 알림 빠지고 닫힘", not st["alerts"] and not st["open"], f"{dt}")
    # 헤라 설정에서 허락 알림 끔 → 노치엔 안 옴(폰 쪽은 그대로)
    c("notch_set", askAlerts=False); time.sleep(0.3)
    a = c("attach", app="ara-test2")
    c("mobile_ai", kind="ask", ask="code-simtest3", tab="t", text="ls")
    time.sleep(0.8)
    st = c("notch_state")
    ok("허락 알림 끔: 노치에 안 뜸 · attach 도 끔으로 답함", not st["alerts"] and not st["open"] and a["ask_alerts"] is False)
    c("mobile_ai", kind="ask-gone", ask="code-simtest3")
    c("notch_set", askAlerts=True)

    leaks = [x for x in windows_of(hdef) if x[1] == pid and x[0] not in before]
    ok("사용자 데스크톱에 창 0", not leaks, str(leaks[:3]))
    ok("포커스를 한 번도 안 가져감", not any(fg_ours), f"{len(fg_ours)} 표본")
    c("quit")
    time.sleep(1.5)
    hp = k32.OpenProcess(0x00100000, False, pid)
    ok("quit 로 꺼짐", not hp or k32.WaitForSingleObject(hp, 3000) == 0)
    json.dump({"results": res, "mons": mons}, open(os.path.join(out, "result.json"), "w", encoding="utf-8"), ensure_ascii=False, indent=1)
    print(f"\n{len(res) - len(fails)}/{len(res)} 통과", "실패: " + ", ".join(fails) if fails else "")
    sys.exit(1 if fails else 0)


if __name__ == "__main__":
    main()
