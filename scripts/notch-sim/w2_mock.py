# W2 프런트 확인 (브라우저 시안 ?surface=notch&open=1): headless Chromium · BelowNormal. 사용자 화면 · 입력 안 건드림.
#   dist 를 127.0.0.1:4179 로 띄운 뒤: python w2_mock.py <캡처 폴더>
# 바탕 = 흰 앱 창이 판 뒤에 걸친 밝은 바탕화면(유리 대비가 가장 나쁜 쪽) · 어두운 바탕화면
import sys as _sys; _sys.stdout.reconfigure(encoding="utf-8", errors="replace"); _sys.stderr.reconfigure(encoding="utf-8", errors="replace")  # 이 PC 콘솔은 cp949 — 한글 · '—' 출력에서 죽지 않게
import ctypes, io, os, re, sys
from PIL import Image
from playwright.sync_api import sync_playwright

ctypes.windll.kernel32.SetPriorityClass(ctypes.windll.kernel32.GetCurrentProcess(), 0x4000)
out = sys.argv[1]; os.makedirs(out, exist_ok=True)
BASE = "http://127.0.0.1:4179/?surface=notch"
WALL = {  # 바탕 무늬는 판 아래(z -1)
    "light": "body{background:linear-gradient(170deg,#d9e6f2,#eee7da)} body::before{content:'';position:fixed;left:15%;top:0;width:55%;height:70%;background:#fff;border-radius:0 0 10px 10px}"
             " body::after{content:'';position:fixed;right:8%;top:0;width:30%;height:55%;background:linear-gradient(160deg,#f6b26b,#f08a5d 50%,#3fa7a0)}",
    "white": "body{background:#fff}",  # 흰 앱 창 위 (연기 유리 막 대비가 가장 낮은 곳)
    "dark": "body{background:linear-gradient(170deg,#141a28,#221c33)} body::before{content:'';position:fixed;left:15%;top:0;width:55%;height:70%;background:#24272e}",
}
COUNT_RAF = "window.__raf=0; const _r=window.requestAnimationFrame.bind(window); window.requestAnimationFrame=(f)=>{window.__raf++; return _r(f)};"
res = []


def ok(name, cond, extra=""):
    res.append(bool(cond)); print(("PASS " if cond else "FAIL ") + name, extra, flush=True)


def lum(c):
    c = [v / 255 for v in c[:3]]; c = [v / 12.92 if v <= 0.04045 else ((v + 0.055) / 1.055) ** 2.4 for v in c]
    return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]


def ratio(a, b):
    x, y = sorted((lum(a), lum(b)), reverse=True); return (x + 0.05) / (y + 0.05)


TEXTS = """[...document.querySelectorAll('.notch .tx1, .notch .tx1 em, .notch code, .notch .cap .new, .notch .sl, .notch .sh b, .notch .sg, .notch .nmon, .notch .mini .mono, .capx .new')]
  .filter(e => e.offsetWidth && [...e.childNodes].some(n => n.nodeType === 3 && n.textContent.trim()))
  .map(e => { const g = document.createRange(); g.selectNodeContents([...e.childNodes].find(n => n.nodeType === 3 && n.textContent.trim())); const r = g.getBoundingClientRect(), cs = getComputedStyle(e);
    return { t: e.textContent.trim().slice(0, 12), c: cs.color, fs: parseFloat(cs.fontSize), x: r.left, y: r.top, w: r.width, h: r.height } })"""

with sync_playwright() as p:
    b = p.chromium.launch(headless=True)
    errs = []

    def page(place, view, wall="light", rm=False, extra=""):
        size = {"width": 480, "height": 400} if place == "top" else {"width": 280, "height": 480}
        pg = b.new_page(viewport=size, reduced_motion="reduce" if rm else "no-preference")
        pg.on("pageerror", lambda e: errs.append(str(e)))
        pg.add_init_script(COUNT_RAF)
        pg.goto(f"{BASE}&open=1&view={view}&place={place}{extra}")
        pg.add_style_tag(content=WALL[wall] + " body::before,body::after{z-index:-1}")
        return pg

    worst = (99, "")
    small = []
    # 장면 캡처 + 대비 (위 · 옆, 밝게 · 어둡게)
    for place in ("top", "left", "right"):
        for view in ("main", "set", "recv", "ask", "mini"):
            for wall in ("light", "dark", "white"):
                if place != "top" and view in ("recv", "mini") and wall != "light":
                    continue
                pg = page(place, view, wall)
                pg.wait_for_timeout(1300)
                if view == "main":
                    pg.locator(".k.dev").first.hover(); pg.wait_for_timeout(450)
                pg.screenshot(path=os.path.join(out, f"m-{place}-{view}-{wall}.png"))
                items = pg.evaluate(TEXTS)
                small += [i for i in items if i["fs"] < 12]
                pg.add_style_tag(content=".notch *, .capx *{color:transparent!important}")
                pg.wait_for_timeout(300)  # 글 색 전환(0.2초)이 끝난 뒤
                bg = Image.open(io.BytesIO(pg.screenshot())).convert("RGB")
                for i in items:
                    col = tuple(int(v) for v in re.findall(r"[\d.]+", i["c"])[:3])
                    px = list(bg.crop((int(i["x"]), int(i["y"]), int(i["x"] + i["w"]), int(i["y"] + i["h"]))).getdata())
                    if not px:
                        continue
                    r5 = sorted(ratio(col, q) for q in px)[len(px) // 20]
                    if r5 < worst[0]:
                        worst = (r5, f"{place}·{view}·{wall}·{i['t']}")
                pg.close()
    ok("글자 12px 이상", not small, str(small[:2]))
    ok(f"대비 가장 낮은 글 {worst[0]:.2f} ≥ 4.5", worst[0] >= 4.5, worst[1])

    # 움직임: 열림 프레임 · 쉬면 rAF 멈춤
    pg = page("top", "main")
    for ms in (60, 140, 260):
        pg.wait_for_timeout(ms - {60: 0, 140: 60, 260: 140}[ms])
        pg.screenshot(path=os.path.join(out, f"m-top-open-{ms:03d}.png"))
    pg.wait_for_timeout(1500)
    a = pg.evaluate("window.__raf"); pg.wait_for_timeout(800); bb = pg.evaluate("window.__raf")
    ok("열린 뒤 쉬면 그리기 멈춤", a == bb, f"{a} → {bb}")
    size = pg.evaluate("[document.querySelector('.notch').offsetWidth, document.querySelector('.notch').offsetHeight]")
    ok("위 판 크기 = 내용 크기", size[0] > 200 and size[1] > 100, str(size))
    # 켜기: 동그라미 + 불티, 키보드: 화살표 · Esc
    pg.locator(".k.dev").nth(2).click(); pg.wait_for_timeout(500)
    ok("켠 기기 키가 동그라미", pg.evaluate("getComputedStyle(document.querySelectorAll('.k.dev')[2]).borderRadius") == "50%")
    pg.locator(".k.dev").first.focus(); pg.keyboard.press("ArrowRight")
    ok("화살표로 다음 키", pg.evaluate("document.activeElement === document.querySelectorAll('.notch button')[1]"))
    pg.keyboard.press("Escape"); pg.wait_for_timeout(900)
    st = pg.evaluate("[document.querySelector('.notch').className, document.querySelector('.notch').offsetHeight, getComputedStyle(document.querySelector('.notch')).opacity]")
    ok("Esc 로 닫힘 · 씨앗으로 들어가 안 보임", "out" in st[0] and st[1] == 0 and st[2] == "0", str(st))
    a = pg.evaluate("window.__raf"); pg.wait_for_timeout(800); bb = pg.evaluate("window.__raf")
    ok("닫히면 그리기 0", a == bb, f"{a} → {bb}")
    pg.close()
    # 고르기 채움이 옮겨감
    pg = page("top", "set"); pg.wait_for_timeout(1200)
    pg.locator(".sg", has_text="길게").click(); pg.wait_for_timeout(900)
    hl = pg.evaluate("(()=>{const s=[...document.querySelectorAll('.seg')][1]; return [s.querySelector('.hl').offsetLeft, [...s.querySelectorAll('.sg')][2].offsetLeft]})()")
    ok("머무는 시간 채움이 길게로", abs(hl[0] - hl[1]) <= 2, str(hl))
    pg.close()
    # 움직임 줄이기
    pg = page("top", "main", rm=True); pg.wait_for_timeout(200)
    h = pg.evaluate("document.querySelector('.notch').offsetHeight")
    run = pg.evaluate("document.getAnimations().filter(a=>a.playState==='running' && a.effect.getTiming().duration > 160).length")
    ok("움직임 줄이기: 0.2초에 다 열림 · 긴 움직임 0", h > 100 and run == 0, f"h {h} 남은 {run}")
    pg.close()
    ok("페이지 오류 0", not errs, str(errs[:3]))
    b.close()
print(f"\n{sum(res)}/{len(res)} 통과")
