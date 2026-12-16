# 넘어가기 스위치(link.cross) 시험: 꺼도 연결은 그대로 · 커서 구간만 없어지고 · 다시 켜면 곧바로 넘어갈 수 있나
#   python scripts/notch-sim/cross_check.py <시험판 hera.exe>
# 1.0.3 까지 노치 넘어가기 = 연결 켜기(link.enabled)라 끄면 연결이 끊기고 '연결 끊김'이 남았다
import sys, os, time, json, shutil
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import sim
from link_sleep_check import Sub, start, stop, PORT, PK, STORE


def main(exe):
    if sim.sim_running(): raise SystemExit("시험판이 이미 떠 있어요")
    res = []
    def ok(name, v, note=""): res.append(bool(v)); print("PASS" if v else "FAIL", name, note)
    shutil.copy(STORE, STORE + ".cross-test")
    try:
        d = json.load(open(STORE, encoding="utf-8"))
        d.pop("link.cross", None)
        d.update({"link.enabled": True, "link.cfg": {"me": "SIM", "role": "main", "filePort": PORT, "side": "right"}, "link.share": {"clip": False},
                  "link.devices": [{"id": PK.hex(), "name": "SUBPC", "os": "win", "mons": [{"id": "S1", "rect": [0, 0, 1920, 1080]}]}]})
        json.dump(d, open(STORE, "w", encoding="utf-8"))
        sim.u32.CreateDesktopW(sim.DESK, None, None, 0, 0x10000000, None)
        _, c = start(exe)
        try:
            st = lambda: c("status")["link"]["state"]
            def until(f, sec):
                a = time.time()
                while time.time() - a < sec:
                    if f(): return time.time() - a
                    time.sleep(0.02)
            c("notch_sim", x=-50000, y=-50000)  # 노치 창(알림 목록)이 뜰 때까지
            until(lambda: c("notch_state"), 15)
            s = Sub()
            ok("처음 이어짐", until(lambda: st() == "connected", 5) is not None)
            ok("기본 = 넘어가기 켜짐 · 구간 있음", c("settings_get")["crossing"] is True and until(lambda: c("input_segs") > 0, 3) is not None, f"{c('input_segs')}개")
            c("settings_set", crossing=False)
            w = until(lambda: c("input_segs") == 0, 2); ok("끄면 구간이 바로 없어짐", w is not None and w < 0.5, f"{w and round(w, 2)}초")
            time.sleep(3)
            ok("끈 뒤에도 연결은 그대로", st() == "connected" and not s.gone, st())
            al = [x["title"] for x in c("notch_state").get("alerts") or []]
            ok("'연결 끊김' 알림이 안 생김", not any("끊김" in t for t in al), al)
            c("settings_set", crossing=True)
            w = until(lambda: c("input_segs") > 0, 2); ok("다시 켜면 곧바로 구간이 돌아옴", w is not None and w < 0.5, f"{w and round(w, 2)}초")
            for _ in range(10): c("settings_set", crossing=False); c("settings_set", crossing=True)
            time.sleep(1)
            ok("10번 끄고 켠 뒤에도 연결 · 구간 그대로", st() == "connected" and not s.gone and c("input_segs") > 0)
            # 두 번 톡톡(link.tap, 1.0.4): 기본 켬 0.4초 · 설정 창처럼 store 에 쓰기만 해도 바로 적용
            ok("두 번 톡톡 기본 켬 · 0.4초", c("settings_get")["tap"] is True and c("input_tap") == 400, f"{c('input_tap')}ms")
            c("store_put", key="link.tap", value=False)
            w = until(lambda: c("input_tap") == 0, 2); ok("설정에서 끄면 바로 꺼짐(store 만 씀)", w is not None and w < 1, f"{w and round(w, 2)}초")
            c("store_put", key="link.tap", value=True)
            w = until(lambda: c("input_tap") == 400, 2); ok("다시 켜면 바로 켜짐", w is not None and w < 1, f"{w and round(w, 2)}초")
            c("store_put", key="link.cross", value=False)
            w = until(lambda: c("input_segs") == 0, 2); ok("노치 스위치처럼 store 만 써도 넘어가기 꺼짐", w is not None and w < 1 and st() == "connected", f"{w and round(w, 2)}초")
            c("store_put", key="link.cross", value=True)
            ok("store 만 써서 다시 켬", until(lambda: c("input_segs") > 0, 2) is not None)
            c("settings_set", crossing=False); c("enable", on=False); c("enable", on=True); s2 = Sub()
            ok("넘어가기 꺼짐은 다시 이어져도 그대로", until(lambda: st() == "connected", 5) is not None and c("input_segs") == 0)
            c("settings_set", crossing=True)
        finally: stop(c)
    finally:
        shutil.move(STORE + ".cross-test", STORE)
    print(f"{sum(res)}/{len(res)} · 남은 시험판: {sim.sim_running()}")
    return 0 if all(res) else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1]))
