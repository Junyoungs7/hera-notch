# 자동 업데이트 시험용 로컬 피드: 폴더를 127.0.0.1:8799 로 내보낸다(이 PC 안에서만). 설치기를 끝까지 보내면, 아니면 30분 뒤 스스로 끝남.
#   python D:/AI/hera-notch/scripts/local-feed.py [폴더]      (기본 D:/AI/hera-notch-out/feed — latest.json · Hera_1.0.0_x64-setup.exe)
import sys as _sys; _sys.stdout.reconfigure(encoding="utf-8", errors="replace"); _sys.stderr.reconfigure(encoding="utf-8", errors="replace")  # 이 PC 콘솔은 cp949
import functools, http.server, os, sys, threading

d = sys.argv[1] if len(sys.argv) > 1 else "D:/AI/hera-notch-out/feed"
done = threading.Event()


class H(http.server.SimpleHTTPRequestHandler):
    def log_message(self, f, *a):
        print("  받음:", self.path, flush=True)

    def copyfile(self, src, out):
        super().copyfile(src, out)
        if self.path.endswith("-setup.exe"):
            print("설치기를 다 보냈어요 — 헤라가 곧 설치하고 다시 켜져요", flush=True)
            done.set()


import socket
try:  # Windows 는 같은 포트를 두 번 열어도 막지 않는다 → 이미 누가 듣고 있으면 멈춤
    socket.create_connection(("127.0.0.1", 8799), timeout=1).close()
    sys.exit("127.0.0.1:8799 를 이미 다른 프로그램이 쓰고 있어요 — 그 프로그램을 끈 뒤 다시 돌려 주세요")
except OSError:
    pass
srv = http.server.ThreadingHTTPServer(("127.0.0.1", 8799), functools.partial(H, directory=d))
threading.Thread(target=srv.serve_forever, daemon=True).start()
print(f"로컬 피드 켬: http://127.0.0.1:8799/latest.json ({os.path.abspath(d)}) — 헤라가 받아 가길 기다려요(30분까지)", flush=True)
print("끝남" if done.wait(30 * 60) else "30분 동안 아무도 안 받아 갔어요 — 끝냄", flush=True)
srv.shutdown()
