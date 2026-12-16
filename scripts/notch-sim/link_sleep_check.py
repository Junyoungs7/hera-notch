# 서브 PC 절전 · 다시 연결 시험 (숨은 데스크톱 · 시험판 · 127.0.0.1 만). 가짜 서브가 인사 뒤 말을 멈춘다 = 절전
#   python scripts/notch-sim/link_sleep_check.py <시험판 hera.exe>
# 시험판엔 트레이 아이콘이 없어 "트레이가 화면 스레드를 기다림"(1.0.0 멈춤의 한쪽)은 여기서 못 본다
import sys, os, time, json, socket, struct, threading, ctypes, shutil, hashlib
from ctypes import wintypes as wt
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import sim
from cryptography.hazmat.primitives.asymmetric.x25519 import X25519PrivateKey as Priv, X25519PublicKey as Pub
from cryptography.hazmat.primitives.ciphers.aead import ChaCha20Poly1305
from cryptography.hazmat.primitives.kdf.hkdf import HKDF
from cryptography.hazmat.primitives import hashes

PORT = 24899
STORE = os.path.join(sim.DATA, "hera.json")
sk = Priv.generate(); PK = sk.public_key().public_bytes_raw()


class Sub:
    """가짜 상대: 인사 → 2초마다 ping. asleep = 아무것도 안 보내고 안 읽음. sock 을 주면 가짜 메인(받은 접속)"""
    def __init__(self, sock=None):
        self.s = sock or socket.create_connection(("127.0.0.1", PORT), timeout=5); self.s.settimeout(5); self.asleep = False; self.n = 0; self.gone = False
        e = Priv.generate(); ce = e.public_key().public_bytes_raw()
        self.frame(json.dumps({"t": "hello", "v": 1, "name": "SLEEPY", "pk": PK.hex(), "eph": ce.hex(), "os": "windows", "input": 1}).encode())
        h = json.loads(self.read()); sp, se = bytes.fromhex(h["pk"]), bytes.fromhex(h["eph"])
        ikm = e.exchange(Pub.from_public_bytes(se)) + sk.exchange(Pub.from_public_bytes(sp))
        key = HKDF(hashes.SHA256(), 32, b"hera-link-v1", b"s2c" + sp + PK + se + ce if sock else b"c2s" + PK + sp + ce + se).derive(ikm)
        self.aead = ChaCha20Poly1305(key)
        self.js({"t": "state", "paired": True})
        self.js({"t": "monitors", "list": [{"id": "S1", "rect": [0, 0, 1920, 1080], "scale": 1, "primary": True}]})
        threading.Thread(target=self.ping, daemon=True).start()
        threading.Thread(target=self.drain, daemon=True).start()

    def frame(self, b): self.s.sendall(struct.pack(">I", len(b)) + b)

    def read(self):
        def full(n):
            b = b""
            while len(b) < n:
                d = self.s.recv(n - len(b))
                if not d: raise EOFError
                b += d
            return b
        return full(struct.unpack(">I", full(4))[0])

    def js(self, o):
        self.frame(self.aead.encrypt(struct.pack(">IQ", 0, self.n), b"\x01" + json.dumps(o).encode(), None)); self.n += 1

    def ping(self):
        try:
            while not self.asleep: self.js({"t": "ping"}); time.sleep(2)
        except OSError: self.gone = True

    def drain(self):
        self.s.settimeout(0.2)
        while not self.asleep:
            try:
                if not self.s.recv(65536): self.gone = True; return
            except TimeoutError: pass
            except OSError: self.gone = True; return


def start(exe):
    eng = os.path.join(sim.DATA, "engine.json"); old = os.path.getmtime(eng) if os.path.exists(eng) else 0
    pid = sim.spawn(f'"{exe}" --sim --sim-link'); t = time.time()
    while (not os.path.exists(eng) or os.path.getmtime(eng) <= old) and time.time() - t < 30: time.sleep(0.2)
    time.sleep(2)
    return pid, sim.Ctl()


def stop(c):
    c("quit"); t = time.time()
    while sim.sim_running() and time.time() - t < 15: time.sleep(0.3)


def back(exe, ok):
    """이 PC 가 서브: 메인이 꺼졌다(40초) 켜지면 저절로 · 빨리 다시 붙나"""
    d = json.load(open(STORE, encoding="utf-8"))
    d.update({"link.enabled": True, "link.cfg": {"me": "SIM", "role": "sub", "filePort": PORT}, "link.share": {"clip": False}, "link.devices": [],
              "link.serverPk": PK.hex(), "link.serverName": "BOSS", "link.serverAddr": "127.0.0.1"})
    json.dump(d, open(STORE, "w", encoding="utf-8"))
    def serve(sec):
        l = socket.create_server(("127.0.0.1", PORT)); l.settimeout(sec); t = time.time()
        try: s = l.accept()[0]
        except TimeoutError: return None, None
        finally: l.close()
        return Sub(s), time.time() - t
    _, c = start(exe)
    try:
        m, _ = serve(40); time.sleep(1); ok("서브: 짝 메인에 저절로 이어짐", m and c("status")["link"]["state"] == "connected")
        time.sleep(11); m.asleep = True; m.s.close(); time.sleep(40)
        m, w = serve(40); ok("서브: 40초 꺼졌던 메인이 켜지면 5초 안에 다시 이어짐", w is not None and w < 5, f"{w and round(w, 1)}초")
        time.sleep(1); ok("서브: 상태도 연결됨", c("status")["link"]["state"] == "connected")
        # 메인이 [연결 해제] = 이어지자마자 끊음 → 깜빡이지 않게 천천히
        n, t = 0, time.time(); m.asleep = True; m.s.close()
        while time.time() - t < 25:
            m, _ = serve(max(0.1, 25 - (time.time() - t)))
            if m: n += 1; time.sleep(0.5); m.asleep = True; m.s.close()
        ok("서브: 바로 끊는 메인엔 천천히 (25초에 4번 이하)", n <= 4, f"{n}번")
    finally: stop(c)


def main(exe):
    if sim.sim_running(): raise SystemExit("시험판이 이미 떠 있어요")
    res = []
    def ok(name, v, note=""): res.append(bool(v)); print("PASS" if v else "FAIL", name, note)
    shutil.copy(STORE, STORE + ".link-test")
    try:
        d = json.load(open(STORE, encoding="utf-8"))
        d.update({"link.enabled": True, "link.cfg": {"me": "SIM", "role": "main", "filePort": PORT, "side": "right"}, "link.share": {"clip": False},
                  "link.devices": [{"id": PK.hex(), "name": "OLD", "os": "mac", "mons": [{"id": "S1", "rect": [0, 0, 1920, 1080]}]}]})
        json.dump(d, open(STORE, "w", encoding="utf-8"))
        big = os.path.join(sim.DATA, "link-test.bin"); open(big, "wb").write(os.urandom(1 << 20) * 48)
        hd = sim.u32.CreateDesktopW(sim.DESK, None, None, 0, 0x10000000, None)
        pid, c = start(exe)
        try:
            n = c("raw_input"); ok("키보드 훅을 막는 raw input 등록 없음", n == 0, f"{n}개")
            c("notch_sim", x=-50000, y=-50000)
            while not c("notch_state"): time.sleep(0.2)
            hw, t = None, time.time()
            while not hw and time.time() - t < 15:  # 노치 창이 자리를 잡을 때까지 (PC 가 바쁘면 늦다)
                hw = next((h for h, p, vis, r in sim.windows_of(hd) if p == pid and r == c("notch_state")["win"]), None) or time.sleep(0.2)
            # 화면 스레드가 답하나 — 0.1초마다, 가장 오래 걸린 시간
            slow, done = [0.0], threading.Event()
            f = ctypes.WinDLL("user32").SendMessageTimeoutW; f.argtypes = [wt.HWND, wt.UINT, wt.WPARAM, wt.LPARAM, wt.UINT, wt.UINT, ctypes.c_void_p]
            def beat():
                while not done.is_set():
                    a = time.time(); f(hw, 0, 0, 0, 0, 5000, None); slow[0] = max(slow[0], time.time() - a); time.sleep(0.1)
            threading.Thread(target=beat, daemon=True).start()
            def state(): return c("status")["link"]["state"]
            def wait(want, sec):
                a = time.time()
                while time.time() - a < sec:
                    if state() == want: return time.time() - a
                    time.sleep(0.05)
            def note(text):
                a = time.time()
                while time.time() - a < 3:
                    for x in c("notch_state").get("alerts") or []:
                        if text in x["title"]: return x
                    time.sleep(0.05)
            s = Sub(); ok("처음 이어짐", wait("connected", 5) is not None); ok("알림: 연결됨", note("SLEEPY 연결됨"))
            ok("이름 = 상대 PC 가 알려 준 이름", c("status")["link"]["peer"] == "SLEEPY" and [d["name"] for d in c("devices")] == ["SLEEPY"], c("status")["link"]["peer"])
            # 1) 보내는 중 절전 → 끊김을 알아챔
            s.asleep = True; threading.Timer(0.3, lambda: sim.Ctl()("send_file", path=big, dev=PK.hex())).start()
            w = wait("waiting", 25); ok("절전 → 끊김을 알아챔 (12초 안)", w is not None and w < 12, f"{w and round(w, 1)}초")
            a = note("SLEEPY 연결 끊김"); ok("알림: 연결 끊김 + 이유", a and a["kind"] == "drop" and "절전" in a["sub"], a and a["sub"])
            # 2) 깨어나 다시 붙음
            s2 = Sub(); w = wait("connected", 5); ok("다시 이어짐 (1초 안)", w is not None and w < 1, f"{w and round(w, 2)}초")
            ok("알림: 다시 연결됨", note("SLEEPY 연결됨")); ok("끊김 알림은 거둠", not any(x["kind"] == "drop" for x in c("notch_state").get("alerts") or []))
            # 3) 끊긴 줄 모르는 사이(8초 전) 다시 붙음 — 옛 연결이 막혀 있어도 새 연결이 산다
            s2.asleep = True; threading.Timer(0.1, lambda: sim.Ctl()("send_file", path=big, dev=PK.hex())).start(); time.sleep(2.5)
            s3 = Sub(); time.sleep(12); ok("막힌 채 다시 붙음 → 새 연결 유지", state() == "connected" and not s3.gone)
            # 4) 끊김 · 이어짐 중에 연결 켜기/끄기를 마구
            for i in range(10):
                c("enable", on=False); c("enable", on=True)
                try: Sub()
                except (OSError, EOFError): pass
            time.sleep(1); s4 = Sub(); ok("켜기/끄기 10번 뒤에도 이어짐", wait("connected", 5) is not None)
            done.set(); ok("화면 스레드가 1초 넘게 멈춘 적 없음", slow[0] < 1, f"가장 길게 {slow[0]:.2f}초")
        finally: stop(c)
        back(exe, ok)
    finally:
        shutil.move(STORE + ".link-test", STORE)
        if os.path.exists(os.path.join(sim.DATA, "link-test.bin")): os.remove(os.path.join(sim.DATA, "link-test.bin"))
    print(f"{sum(res)}/{len(res)} · 남은 시험판: {sim.sim_running()}")
    return 0 if all(res) else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1]))
