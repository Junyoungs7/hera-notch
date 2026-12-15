# 노치 프런트 모양 캡처: 헤드리스 크롬(창 없음, 낮은 우선순위, 하나씩). 미리 `npx vite preview --port 4179` (dist).
#   python scripts/notch-sim/shot_mock.py <캡처 폴더> <이름>=<쿼리> ...
import sys as _sys; _sys.stdout.reconfigure(encoding="utf-8", errors="replace"); _sys.stderr.reconfigure(encoding="utf-8", errors="replace")  # 이 PC 콘솔은 cp949 — 한글 · '—' 출력에서 죽지 않게
import os, subprocess, sys, tempfile
CHROME = r"C:\Program Files\Google\Chrome\Application\chrome.exe"
out = sys.argv[1]
prof = os.path.join(tempfile.gettempdir(), "hera-notch-chrome")
for arg in sys.argv[2:]:
    name, q = arg.split("=", 1)
    png = os.path.join(out, name + ".png")
    p = subprocess.Popen([CHROME, "--headless=new", "--disable-gpu", "--hide-scrollbars", "--no-first-run", f"--user-data-dir={prof}", "--window-size=480,400",
                          "--default-background-color=3a4a68ff", "--virtual-time-budget=4000", f"--screenshot={png}", f"http://localhost:4179/?surface=notch&{q}"],
                         creationflags=0x00004000 | 0x08000000, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)  # BELOW_NORMAL · 창 없음
    p.wait(timeout=60)
    print(name, os.path.exists(png))
