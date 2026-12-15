# 글라스(창 뒤 흐림)가 노치 모양을 따라가는지 시험 — DWM 단계(WebView2 없이 Win32 창 하나).
#   python glass_test.py run <캡처 폴더>   숨은 데스크톱에서 방식별 자식 창을 띄워 API 결과 · 맞춤 시험 · 캡처를 모음 (사용자 화면 안 건드림)
#   python glass_test.py show [방식]       준영님이 직접: 주 모니터 위 가운데에 8초 띄웠다 꺼짐(포커스 안 가져감). 방식 = smoke | backdrop | accent | corner
# 방식: backdrop = Win11 DWMWA_SYSTEMBACKDROP_TYPE(Acrylic) + 판 모양 SetWindowRgn
#       accent   = SetWindowCompositionAttribute(ACRYLICBLURBEHIND, Win10 방식 · window-vibrancy 의 acrylic 과 같음) + SetWindowRgn
#       corner   = 판 크기 창 + DWMWA_WINDOW_CORNER_PREFERENCE(둥글게) + backdrop (모양은 DWM 모서리만)
#       smoke    = 연기 유리(준영님 결정): 흐림 없는 어두운 막 88% · 위 가는 빛 선 · 판 모양(8px 뜬 둥근 섬). 낟알은 GDI 로 안 그림.
#                  보기만 같게 하려고 이 시험은 LAYERED 알파(창 전체 88%)를 씀 — 앱은 LAYERED 없이 투명 웹뷰 + 창 영역으로 같은 모습을 그림
import sys as _sys; _sys.stdout.reconfigure(encoding="utf-8", errors="replace"); _sys.stderr.reconfigure(encoding="utf-8", errors="replace")  # 이 PC 콘솔은 cp949 — 한글 · '—' 출력에서 죽지 않게
import ctypes, ctypes.wintypes as W, json, os, subprocess, sys, time

u32, k32, gdi, dwm = ctypes.WinDLL("user32", use_last_error=True), ctypes.WinDLL("kernel32", use_last_error=True), ctypes.windll.gdi32, ctypes.windll.dwmapi
for f in ("CreateWindowExW", "WindowFromPoint", "CreateDesktopW", "OpenDesktopW"):
    getattr(u32, f).restype = W.HANDLE
u32.CreateWindowExW.argtypes = [W.DWORD, W.LPCWSTR, W.LPCWSTR, W.DWORD, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int, W.HWND, W.HMENU, W.HINSTANCE, W.LPVOID]
u32.DefWindowProcW.argtypes = [W.HWND, W.UINT, W.WPARAM, W.LPARAM]; u32.DefWindowProcW.restype = ctypes.c_ssize_t
u32.WindowFromPoint.argtypes = [W.POINT]
gdi.CreateRoundRectRgn.restype = gdi.CreateRectRgn.restype = gdi.CreateHatchBrush.restype = gdi.GetStockObject.restype = W.HANDLE
gdi.CombineRgn.argtypes = [W.HANDLE, W.HANDLE, W.HANDLE, ctypes.c_int]
u32.SetWindowRgn.argtypes = [W.HWND, W.HANDLE, W.BOOL]
u32.BeginPaint.restype = W.HANDLE; u32.BeginPaint.argtypes = [W.HWND, ctypes.c_void_p]; u32.EndPaint.argtypes = [W.HWND, ctypes.c_void_p]
u32.FillRect.argtypes = [W.HANDLE, ctypes.c_void_p, W.HANDLE]; gdi.SelectObject.argtypes = [W.HANDLE, W.HANDLE]; gdi.SetDCBrushColor.argtypes = [W.HANDLE, W.DWORD]
u32.SetLayeredWindowAttributes.argtypes = [W.HWND, W.DWORD, ctypes.c_ubyte, W.DWORD]
gdi.FrameRgn.argtypes = [W.HANDLE, W.HANDLE, W.HANDLE, ctypes.c_int, ctypes.c_int]; gdi.DeleteObject.argtypes = [W.HANDLE]; u32.GetWindowRect.argtypes = [W.HWND, ctypes.c_void_p]
WNDPROC = ctypes.WINFUNCTYPE(ctypes.c_ssize_t, W.HWND, W.UINT, W.WPARAM, W.LPARAM)
DESK = "hera-glass-desk"
PW, PH, R = 272, 174, 28  # W1 판 크기 · 아래 모서리


class WC(ctypes.Structure):
    _fields_ = [("cbSize", W.UINT), ("style", W.UINT), ("lpfnWndProc", WNDPROC), ("cbClsExtra", ctypes.c_int), ("cbWndExtra", ctypes.c_int),
                ("hInstance", W.HINSTANCE), ("hIcon", W.HANDLE), ("hCursor", W.HANDLE), ("hbrBackground", W.HANDLE), ("lpszMenuName", W.LPCWSTR),
                ("lpszClassName", W.LPCWSTR), ("hIconSm", W.HANDLE)]


class ACCENT(ctypes.Structure):
    _fields_ = [("state", ctypes.c_int), ("flags", ctypes.c_int), ("color", ctypes.c_uint32), ("anim", ctypes.c_int)]


class WCAD(ctypes.Structure):
    _fields_ = [("attr", ctypes.c_int), ("data", ctypes.c_void_p), ("size", ctypes.c_size_t)]


proc = WNDPROC(lambda h, m, w, l: u32.DefWindowProcW(h, m, w, l))


def cls(name, brush):
    wc = WC(); wc.cbSize = ctypes.sizeof(WC); wc.lpfnWndProc = proc; wc.hInstance = k32.GetModuleHandleW(None); wc.hbrBackground = brush; wc.lpszClassName = name
    u32.RegisterClassExW(ctypes.byref(wc))


def dwm_set(h, attr, val):
    v = ctypes.c_int(val)
    return dwm.DwmSetWindowAttribute(W.HWND(h), attr, ctypes.byref(v), 4) & 0xFFFFFFFF


def notch_rgn():
    """위는 각지고 아래 두 모서리만 둥근 판 모양 = 위 절반 사각형 ∪ 둥근 사각형"""
    a = gdi.CreateRectRgn(0, 0, PW, PH // 2); b = gdi.CreateRoundRectRgn(0, 0, PW + 1, PH + 1, R * 2, R * 2)
    gdi.CombineRgn(a, a, b, 2)  # RGN_OR
    return a


def make(mode, x, y):
    """방식대로 노치 창을 만들고 API 결과를 돌려줌"""
    out = {}
    h = u32.CreateWindowExW(0x08000000 | 0x80 | 0x8, "HeraGlass", "hera-glass", 0x80000000, x, y, PW, PH, None, None, None, None)  # NOACTIVATE·TOOLWINDOW·TOPMOST, WS_POPUP
    out["dark"] = dwm_set(h, 20, 1)  # DWMWA_USE_IMMERSIVE_DARK_MODE
    if mode in ("backdrop", "corner"):
        m = (ctypes.c_int * 4)(-1, -1, -1, -1)
        out["extend"] = dwm.DwmExtendFrameIntoClientArea(W.HWND(h), m) & 0xFFFFFFFF
        out["backdrop"] = dwm_set(h, 38, 3)  # DWMWA_SYSTEMBACKDROP_TYPE = DWMSBT_TRANSIENTWINDOW(Acrylic)
    if mode == "accent":
        a = ACCENT(4, 2, 0x99141618, 0)  # ACCENT_ENABLE_ACRYLICBLURBEHIND, 바탕 막 = ABGR
        d = WCAD(19, ctypes.cast(ctypes.pointer(a), ctypes.c_void_p), ctypes.sizeof(a))
        out["accent"] = bool(u32.SetWindowCompositionAttribute(W.HWND(h), ctypes.byref(d)))
    if mode == "corner":
        out["corner"] = dwm_set(h, 33, 2)  # DWMWA_WINDOW_CORNER_PREFERENCE = DWMWCP_ROUND
    else:
        out["region"] = bool(u32.SetWindowRgn(W.HWND(h), notch_rgn(), True))
    u32.ShowWindow(W.HWND(h), 4)  # SW_SHOWNOACTIVATE
    return h, out


def pump(sec):
    msg = W.MSG(); end = time.time() + sec
    while time.time() < end:
        while u32.PeekMessageW(ctypes.byref(msg), None, 0, 0, 1):
            u32.TranslateMessage(ctypes.byref(msg)); u32.DispatchMessageW(ctypes.byref(msg))
        time.sleep(0.01)


def grab(path, x, y, w, hh, hwnd=None):
    """hwnd 있으면 PrintWindow, 없으면 이 데스크톱 화면 DC 에서 BitBlt"""
    from PIL import Image
    sdc = u32.GetDC(0); mdc = gdi.CreateCompatibleDC(sdc); bmp = gdi.CreateCompatibleBitmap(sdc, w, hh); gdi.SelectObject(mdc, bmp)
    ok = u32.PrintWindow(W.HWND(hwnd), mdc, 2) if hwnd else gdi.BitBlt(mdc, 0, 0, w, hh, sdc, x, y, 0x00CC0020)
    buf = ctypes.create_string_buffer(w * hh * 4)
    bi = (ctypes.c_uint32 * 10)(40, w, (-hh) & 0xFFFFFFFF, 1 | (32 << 16), 0, 0, 0, 0, 0, 0)
    gdi.GetDIBits(mdc, bmp, 0, hh, buf, bi, 0)
    gdi.DeleteObject(bmp); gdi.DeleteDC(mdc); u32.ReleaseDC(0, sdc)
    img = Image.frombuffer("RGBA", (w, hh), buf, "raw", "BGRA", 0, 1).convert("RGB"); img.save(path)
    return bool(ok), len(set(img.getdata()))


def child(out_dir, mode):
    cls("HeraGlassBack", gdi.CreateHatchBrush(5, 0x0045D0F5))  # HS_DIAGCROSS, 노랑 빗금 = 흐림이 되면 번져 보일 바탕
    cls("HeraGlass", gdi.GetStockObject(4))  # BLACK_BRUSH (확장 프레임에선 검정 = 흐림이 비침)
    back = u32.CreateWindowExW(0x08000000 | 0x80, "HeraGlassBack", "back", 0x80000000 | 0x10000000, 0, 0, 800, 400, None, None, None, None)
    x = (800 - PW) // 2
    h, res = make(mode, x, 0)
    pump(1.5)
    pt = lambda px, py: u32.WindowFromPoint(W.POINT(px, py))
    res["hit_inside"] = pt(x + PW // 2, PH // 2) == h
    res["hit_corner_passes"] = pt(x + 3, PH - 3) == back  # 아래 왼 모서리 바깥(둥근 자리) → 뒤 창
    res["hit_below_passes"] = pt(x + PW // 2, PH + 10) == back
    res["printwindow"] = grab(os.path.join(out_dir, f"glass-{mode}-printwindow.png"), 0, 0, PW, PH, h)
    res["screen_bitblt"] = grab(os.path.join(out_dir, f"glass-{mode}-screen.png"), x - 40, 0, PW + 80, PH + 40)
    json.dump(res, open(os.path.join(out_dir, f"glass-{mode}.json"), "w"), indent=1)


def run(out_dir):
    os.makedirs(out_dir, exist_ok=True)

    class SI(ctypes.Structure):
        _fields_ = [("cb", W.DWORD), ("r", W.LPWSTR), ("desk", W.LPWSTR), ("t", W.LPWSTR)] + [(f"d{i}", W.DWORD) for i in range(8)] + \
                   [("show", W.WORD), ("cb2", W.WORD), ("r2", ctypes.c_void_p), ("i", W.HANDLE), ("o", W.HANDLE), ("e", W.HANDLE)]

    class PI(ctypes.Structure):
        _fields_ = [("hp", W.HANDLE), ("ht", W.HANDLE), ("pid", W.DWORD), ("tid", W.DWORD)]
    hd = u32.CreateDesktopW(DESK, None, None, 0, 0x10000000, None)
    if not hd:
        raise OSError(ctypes.get_last_error(), "CreateDesktop")
    out = {"build": sys.getwindowsversion().build}
    for mode in ("backdrop", "accent", "corner"):
        si = SI(); si.cb = ctypes.sizeof(SI); si.desk = "WinSta0\\" + DESK; pi = PI()
        cmd = f'"{sys.executable}" "{os.path.abspath(__file__)}" child "{os.path.abspath(out_dir)}" {mode}'
        if not k32.CreateProcessW(None, ctypes.create_unicode_buffer(cmd), None, None, False, 0x08000000 | 0x4000, None, None, ctypes.byref(si), ctypes.byref(pi)):
            raise OSError(ctypes.get_last_error(), "CreateProcess")
        k32.WaitForSingleObject(pi.hp, 30000)
        p = os.path.join(out_dir, f"glass-{mode}.json")
        out[mode] = json.load(open(p)) if os.path.exists(p) else "결과 없음"
        print(mode, out[mode], flush=True)
    u32.CloseDesktop(hd)
    json.dump(out, open(os.path.join(out_dir, "glass-result.json"), "w"), indent=1, ensure_ascii=False)


SW, SH, SR, GAP = 240, 128, 22, 8  # 지금 노치 판(W2 · 위 자리)


def smoke_proc(h, m, w, l):
    if m == 0x0F:  # WM_PAINT: 막 색 채우고 맨 위 1px 빛 선(흰 26% 를 막 위에 얹은 색)
        ps = (ctypes.c_byte * 72)()
        dc = u32.BeginPaint(W.HWND(h), ps)
        rc = W.RECT(0, 0, SW, SH + GAP)
        gdi.SelectObject(dc, gdi.GetStockObject(18)); gdi.SelectObject(dc, gdi.GetStockObject(8))  # DC_BRUSH, NULL_PEN
        gdi.SetDCBrushColor(dc, 0x001A1412); u32.FillRect(dc, ctypes.byref(rc), gdi.GetStockObject(18))
        rgn = gdi.CreateRoundRectRgn(0, GAP, SW + 1, SH + GAP + 1, SR * 2, SR * 2)
        gdi.SetDCBrushColor(dc, 0x00373230); gdi.FrameRgn(dc, rgn, gdi.GetStockObject(18), 1, 1); gdi.DeleteObject(rgn)  # 가장자리 머리카락 선(흰 12%)
        gdi.SetDCBrushColor(dc, 0x00565350); line = W.RECT(SR // 2, GAP, SW - SR // 2, GAP + 1); u32.FillRect(dc, ctypes.byref(line), gdi.GetStockObject(18))
        u32.EndPaint(W.HWND(h), ps)
        return 0
    return u32.DefWindowProcW(h, m, w, l)


smoke_cb = WNDPROC(smoke_proc)


def show_smoke():
    wc = WC(); wc.cbSize = ctypes.sizeof(WC); wc.lpfnWndProc = smoke_cb; wc.hInstance = k32.GetModuleHandleW(None); wc.lpszClassName = "HeraSmoke"
    u32.RegisterClassExW(ctypes.byref(wc))
    x = (u32.GetSystemMetrics(0) - SW) // 2
    h = u32.CreateWindowExW(0x08000000 | 0x80 | 0x8 | 0x80000, "HeraSmoke", "hera-smoke", 0x80000000, x, 0, SW, SH + GAP, None, None, None, None)  # +LAYERED
    # 양성 대조: 먼저 3초는 불투명(255) — 이것도 안 보이면 창 길 문제, 이건 보이고 88% 가 안 보이면 어두운 바탕 위 어두운 막이라 묻힘
    res = {"opaque": bool(u32.SetLayeredWindowAttributes(W.HWND(h), 0, 255, 2))}
    rgn = gdi.CreateRoundRectRgn(0, GAP, SW + 1, SH + GAP + 1, SR * 2, SR * 2)
    res["region"] = bool(u32.SetWindowRgn(W.HWND(h), rgn, True))
    u32.ShowWindow(W.HWND(h), 4)  # SW_SHOWNOACTIVATE
    u32.UpdateWindow(W.HWND(h))
    r = W.RECT(); u32.GetWindowRect(W.HWND(h), ctypes.byref(r))
    res["rect"] = [r.left, r.top, r.right - r.left, r.bottom - r.top]; res["visible"] = bool(u32.IsWindowVisible(W.HWND(h)))
    print("smoke", res)
    print("1) 3초: 불투명 판 (보여야 해요)", flush=True)
    pump(3)
    res88 = bool(u32.SetLayeredWindowAttributes(W.HWND(h), 0, 224, 2))  # 224/255 = 88%
    print(f"2) 8초: 연기 유리 88% ({res88}) — 그다음 꺼져요", flush=True)
    pump(8)
    u32.DestroyWindow(W.HWND(h))


def show(mode):
    if mode == "smoke":
        return show_smoke()
    cls("HeraGlass", gdi.GetStockObject(4))
    x = (u32.GetSystemMetrics(0) - PW) // 2
    h, res = make(mode, x, 0)
    print(mode, res, "— 8초 뒤 꺼져요")
    pump(8)
    u32.DestroyWindow(W.HWND(h))


if __name__ == "__main__":
    a = sys.argv[1:]
    if a[0] == "child":
        sys.stderr = open(os.path.join(a[1], f"glass-{a[2]}.err.txt"), "w")
    {"run": lambda: run(a[1]), "child": lambda: child(a[1], a[2]), "show": lambda: show(a[1] if len(a) > 1 else "smoke")}[a[0]]()
