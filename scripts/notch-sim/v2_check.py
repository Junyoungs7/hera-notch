# v2 겉모습 시안 확인: headless Chromium(창 없음) · BelowNormal. 사용자 화면 · 입력 안 건드림.
#   python v2_check.py <시안 html> <캡처 폴더>
# 글자 대비 = 글을 투명하게 한 화면에서 글 상자 뒤 화소를 읽어, 글 색과의 WCAG 대비 하위 5% 값을 씀(유리 뒤 무늬까지 반영)
import sys as _sys; _sys.stdout.reconfigure(encoding="utf-8", errors="replace"); _sys.stderr.reconfigure(encoding="utf-8", errors="replace")  # 이 PC 콘솔은 cp949 — 한글 · '—' 출력에서 죽지 않게
import ctypes, io, os, re, sys, time
from PIL import Image
from playwright.sync_api import sync_playwright

ctypes.windll.kernel32.SetPriorityClass(ctypes.windll.kernel32.GetCurrentProcess(), 0x4000)
page_path, out = sys.argv[1], sys.argv[2]
os.makedirs(out, exist_ok=True)
url = "file:///" + os.path.abspath(page_path).replace("\\", "/")
res = []


def ok(name, cond, extra=""):
    res.append(bool(cond)); print(("PASS " if cond else "FAIL ") + name, extra, flush=True)


def lum(c):
    c = [v / 255 for v in c[:3]]
    c = [v / 12.92 if v <= 0.04045 else ((v + 0.055) / 1.055) ** 2.4 for v in c]
    return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]


def ratio(a, b):
    la, lb = sorted((lum(a), lum(b)), reverse=True)
    return (la + 0.05) / (lb + 0.05)


TEXTS = """[...document.querySelectorAll('.nt .tx1, .nt .tx1 em, .nt code, .nt .cap .new, .nt .sl, .nt .sh b, .nt .sg, .nt .mon, .nt .mini .mono, .nt .st2')]
  .filter(e => e.offsetWidth && [...e.childNodes].some(n => n.nodeType === 3 && n.textContent.trim()))
  .map(e => { const g = document.createRange(); g.selectNodeContents(e); const r = g.getBoundingClientRect(), st = e.closest('.st'), cs = getComputedStyle(e);
    return { d: [...st.classList].find(c => /^d[A-D]$/.test(c)), v: st.dataset.v, t: e.textContent.trim().slice(0, 14), c: cs.color, fs: parseFloat(cs.fontSize),
      x: r.left + scrollX, y: r.top + scrollY, w: r.width, h: r.height } })"""

with sync_playwright() as p:
    b = p.chromium.launch(headless=True)
    pg = b.new_page(viewport={"width": 1480, "height": 1000})
    errs = []; pg.on("pageerror", lambda e: errs.append(str(e)))
    worst = {}
    for wp in ("light", "dark"):
        pg.goto(url + f"?static=1&wp={wp}"); pg.wait_for_timeout(400)
        pg.evaluate("cells.filter(([c,v])=>v==='panel').forEach(([c])=>c.caption('MAC-MINI 켜짐'))"); pg.wait_for_timeout(500)
        pg.locator("#grid").screenshot(path=os.path.join(out, f"v2-{wp}.png"))
        items = pg.evaluate(TEXTS)
        pg.evaluate("document.body.classList.add('measure')"); pg.wait_for_timeout(100)
        bg = Image.open(io.BytesIO(pg.screenshot(full_page=True))).convert("RGB")
        pg.evaluate("document.body.classList.remove('measure')")
        small = [i for i in items if i["fs"] < 12]
        ok(f"{wp}: 글자 12px 이상 ({len(items)}개)", not small, str(small[:2]))
        for i in items:
            col = tuple(int(v) for v in re.findall(r"[\d.]+", i["c"])[:3])
            box = bg.crop((int(i["x"]), int(i["y"]), int(i["x"] + i["w"]), int(i["y"] + i["h"])))
            rs = sorted(ratio(col, px) for px in box.getdata())
            r5 = rs[len(rs) // 20] if rs else 0
            k = (i["d"], wp)
            if k not in worst or r5 < worst[k][0]:
                worst[k] = (r5, i["v"], i["t"])
    for d in "ABCD":
        for wp in ("light", "dark"):
            r5, v, t = worst[(f"d{d}", wp)]
            ok(f"대비 {d} · {wp} 바탕: 가장 낮은 글 {r5:.2f} ≥ 4.5", r5 >= 4.5, f"({v} · {t})")
    body = pg.evaluate("document.body.innerText")
    emo = re.findall(r"[\U0001F300-\U0001FAFF☀-➿]", body)
    ok("이모지 0", not emo, str(emo[:5]))

    # 움직임: 다시 열기 → 쉬면 루프 멈춤, 닫으면 그리기 0
    pg.goto(url); pg.wait_for_timeout(300)
    for ms in (80, 200, 400):
        pg.wait_for_timeout(ms - (80 if ms > 80 else 0) if ms != 80 else 80)
        pg.locator("#grid").screenshot(path=os.path.join(out, f"v2-open-{ms:03d}.png"))
    pg.wait_for_timeout(1800)
    f1 = pg.evaluate("[document.querySelector('#mt').textContent, +document.querySelector('#mf').textContent]"); pg.wait_for_timeout(1000)
    f2 = pg.evaluate("+document.querySelector('#mf').textContent")
    ok("열린 뒤 쉬면 그리는 프레임 그대로", f1[0] == "쉼" and f1[1] == f2, f"{f1} → {f2}")
    pg.evaluate("closeAll()"); pg.wait_for_timeout(1200)
    f1 = pg.evaluate("[document.querySelector('#mt').textContent, +document.querySelector('#mf').textContent]"); pg.wait_for_timeout(1000)
    f2 = pg.evaluate("+document.querySelector('#mf').textContent")
    hidden = pg.evaluate("[...document.querySelectorAll('.nt')].every(e => getComputedStyle(e).opacity === '0' && e.offsetHeight === 0)")
    ok("닫으면 20개 다 안 보이고 그리기 0", hidden and f1[0] == "쉼" and f1[1] == f2, f"{hidden} {f1} → {f2}")
    # 누르기: 허락 → 허락했어요, 설정 고르기
    pg.evaluate("openAll()"); pg.wait_for_timeout(1500)
    pg.locator(".st.dA[data-v=ask] [data-a=allow]").click(); pg.wait_for_timeout(500)
    ok("허락 누르면 허락했어요", "허락했어요" in pg.locator(".st.dA[data-v=ask]").inner_text())
    pg.locator(".st.dB[data-v=set] .sg[data-v='500']").click(); pg.wait_for_timeout(700)
    hl = pg.evaluate("(()=>{const s=document.querySelector('.st.dB[data-v=set]'); const h=s.querySelector('.hl'), g=s.querySelector('.sg[data-v=\"500\"]'); return [h.offsetLeft, g.offsetLeft]})()")
    ok("고르기 채움이 길게로 옮겨감", abs(hl[0] - hl[1]) <= 2, str(hl))
    pg.locator(".st.dD[data-v=panel] .dev[data-i='2']").click(); pg.wait_for_timeout(500)
    ok("D: 켠 기기가 동그라미로", pg.evaluate("getComputedStyle(document.querySelector('.st.dD[data-v=panel] .dev[data-i=\"2\"]')).borderRadius") == "50%")
    pg.locator(".st.dB[data-v=panel]").screenshot(path=os.path.join(out, "v2-B-panel.png"))

    pg.emulate_media(reduced_motion="reduce"); pg.goto(url); pg.wait_for_timeout(800)
    hs = pg.evaluate("[...document.querySelectorAll('.nt')].map(e=>e.offsetHeight)")
    run = pg.evaluate("document.getAnimations().filter(a=>a.playState==='running' && a.effect.getTiming().duration > 160).length")
    ok("움직임 줄이기: 0.8초에 다 열림(마지막 칸이 0.48초에 열기 시작) · 긴 움직임 0", min(hs) > 20 and run == 0, f"min h {min(hs)} 남은 {run}")
    ok("페이지 오류 0", not errs, str(errs[:3]))
    b.close()
print(f"\n{sum(res)}/{len(res)} 통과")
