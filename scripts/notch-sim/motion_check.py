# 움직임 비교 시안 확인: headless Chromium(창 없음), 이 프로세스와 자식은 BelowNormal. 사용자 화면 · 입력 안 건드림.
#   python motion_check.py <시안 html> <캡처 폴더>
import sys as _sys; _sys.stdout.reconfigure(encoding="utf-8", errors="replace"); _sys.stderr.reconfigure(encoding="utf-8", errors="replace")  # 이 PC 콘솔은 cp949 — 한글 · '—' 출력에서 죽지 않게
import ctypes, os, sys, time
from playwright.sync_api import sync_playwright

ctypes.windll.kernel32.SetPriorityClass(ctypes.windll.kernel32.GetCurrentProcess(), 0x4000)  # 자식(브라우저)도 물려받음
page_path, out = sys.argv[1], sys.argv[2]
os.makedirs(out, exist_ok=True)
url = "file:///" + os.path.abspath(page_path).replace("\\", "/")
res = []


def ok(name, cond, extra=""):
    res.append(bool(cond))
    print(("PASS " if cond else "FAIL ") + name, extra, flush=True)


with sync_playwright() as p:
    b = p.chromium.launch(headless=True)
    pg = b.new_page(viewport={"width": 1280, "height": 1900})
    errs = []
    pg.on("pageerror", lambda e: errs.append(str(e)))
    pg.goto(url)
    stages = pg.locator(".stages")
    size = lambda s: pg.evaluate(f"(()=>{{const e=document.querySelector('{s} .notch');return [e.offsetWidth,e.offsetHeight,getComputedStyle(e).opacity]}})()")
    meter = lambda: pg.evaluate("[document.querySelector('#mt').textContent, +document.querySelector('#mf').textContent]")

    def scene(name, settle=1.6, frames=()):
        pg.evaluate(f"void SC.{name}()")
        t0 = time.time()
        for ms in frames:
            time.sleep(max(0, t0 + ms / 1000 - time.time()))
            stages.screenshot(path=os.path.join(out, f"{name}-{ms:04d}.png"))
        time.sleep(max(0, t0 + settle - time.time()))
        stages.screenshot(path=os.path.join(out, f"{name}-end.png"))

    scene("open", frames=(60, 140, 260))
    a, bb = size("#A"), size("#B")
    ok("열기: 두 무대 끝 크기가 같음(용수철이 r4 와 같은 판 크기로 앉음)", abs(a[0] - bb[0]) < 1 and abs(a[1] - bb[1]) < 1, f"{a} {bb}")
    m1 = meter(); time.sleep(1.0); m2 = meter()
    ok("쉬면 용수철 루프가 멈춤(그린 프레임 그대로)", m1[0] == "쉼" and m1[1] == m2[1], f"{m1} → {m2}")
    scene("led", frames=(80, 240))
    scene("cross", frames=(150,))
    scene("set", settle=3.4, frames=(1000, 1700, 1780))
    scene("close", frames=(40, 140, 260))
    bb = size("#B")
    ok("닫기: 제안 쪽이 씨앗으로 들어가고 안 보임", bb[1] == 0 and float(bb[2]) == 0, str(bb))
    m1 = meter(); time.sleep(1.0); m2 = meter()
    ok("닫혀 있으면 그리기 0", m1[0] == "쉼" and m1[1] == m2[1], f"{m1} → {m2}")
    scene("recv", settle=1.8, frames=(560, 640, 800))
    scene("ask", settle=1.8, frames=(600,))
    scene("mini", settle=1.2, frames=(120,))
    a, bb = size("#A"), size("#B")
    ok("허락 1: 두 무대 같은 작은 크기", abs(a[0] - bb[0]) < 1 and abs(a[1] - bb[1]) < 1, f"{a} {bb}")
    scene("allow", settle=4.0, frames=(1250, 1400, 2600))
    scene("flip", settle=3.0, frames=(300, 700))
    a, bb = size("#A"), size("#B")
    ok("빠르게 열다 닫다 → 허락: 끝 크기 같음(끊김 없이 이어받음)", abs(a[0] - bb[0]) < 1 and abs(a[1] - bb[1]) < 1, f"{a} {bb}")
    scene("close")
    pg.evaluate("SC.key()"); time.sleep(0.05)
    a, bb = size("#A"), size("#B")
    stages.screenshot(path=os.path.join(out, "key-0050.png"))
    ok("단축키: 50ms 에 이미 다 열림(움직임 없음)", bb[1] > 100 and a[1] > 100, f"{a} {bb}")

    # 움직임 줄이기(Windows "애니메이션 효과" 끔과 같은 미디어)
    pg.emulate_media(reduced_motion="reduce")
    pg.goto(url)
    ok("움직임 줄이기: 상자가 켜져 시작", pg.evaluate("document.querySelector('#rm').checked"))
    pg.evaluate("SC.open()"); time.sleep(0.25)
    anims = pg.evaluate("document.getAnimations().filter(a=>a.playState==='running' && a.effect && a.effect.getTiming().duration > 160).length")
    bb = size("#B")
    ok("움직임 줄이기: 0.25초에 이미 끝 크기 · 긴 움직임 0", bb[1] > 100 and anims == 0, f"{bb} 남은 움직임 {anims}")
    stages.screenshot(path=os.path.join(out, "reduced-open.png"))
    ok("페이지 오류 0", not errs, str(errs[:3]))
    b.close()

print(f"\n{sum(res)}/{len(res)} 통과")
sys.exit(0 if all(res) else 1)
