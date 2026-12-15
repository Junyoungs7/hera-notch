# 판 모서리 계단 확인: 실제 창 캡처(PrintWindow + 창 영역 마스크)의 아래 왼쪽 모서리를 4배로 키워 앞뒤를 나란히.
#   python edge_check.py <앞 png> <뒤 png> <출력 png>
# 모서리 곡선을 45° 로 가로지르며 화소 밝기를 찍음. 영역이 판을 잘라 먹으면 판에서 바로 바탕으로 뜀(계단),
# 웹뷰 곡선이 살면 판과 바깥(PrintWindow 에선 투명 = 검정) 사이에 중간 밝기가 낌.
import sys as _sys; _sys.stdout.reconfigure(encoding="utf-8", errors="replace")  # 이 PC 콘솔은 cp949
import sys
from PIL import Image

R = 22  # 판 모서리(논리 px, 시험판 배율 1)


def corner(path):
    im = Image.open(path).convert("RGB")
    w, h = im.size
    px = im.load()
    bg = px[w - 2, h - 2]
    far = lambda p: sum((a - b) ** 2 for a, b in zip(p, bg)) > 40 ** 2  # 바탕과 다름 = 판
    xs = [x for x in range(w) for y in range(0, h, 2) if far(px[x, y])]
    ys = [y for y in range(h) for x in range(0, w, 2) if far(px[x, y])]
    x0, y1 = min(xs), max(ys)  # 판(또는 넓힌 영역)의 왼쪽 · 아래 끝
    # 곡선 중심에서 왼쪽 아래 45° 로 나가며 (가장자리 앞뒤 화소)
    cx, cy = x0 + R, y1 - R
    ray = []
    for d in range(10, 40):
        x, y = round(cx - d * 0.7071), round(cy + d * 0.7071)
        if 0 <= x < w and 0 <= y < h and (not ray or ray[-1][0] != (x, y)):
            ray.append(((x, y), sum(px[x, y])))  # 밝기 합(판 ~90 · 투명 화소는 PrintWindow 에서 검정 0 · 바탕 파랑 ~240)
    c = im.crop((x0 - 4, y1 - 28, x0 + 28, y1 + 4))
    return c.resize((c.width * 4, c.height * 4), Image.NEAREST), [v for _, v in ray]


a, b = corner(sys.argv[1]), corner(sys.argv[2])
out = Image.new("RGB", (a[0].width * 2 + 16, a[0].height), (255, 255, 255))
out.paste(a[0], (0, 0)); out.paste(b[0], (a[0].width + 16, 0))
out.save(sys.argv[3])
# 중간 단계 = 판 밝기와 바깥(검정 0 또는 바탕) 사이 값 — 판 가장자리 안팎 15% 를 뺀 것
def mid(r):
    film = sorted(r[:6])[3]
    return sum(1 for v in r if 0 < v < film * 0.85 or film * 1.15 < v < 200)
print("45° 밝기(판→바깥) 앞:", a[1], "중간", mid(a[1]))
print("45° 밝기(판→바깥) 뒤:", b[1], "중간", mid(b[1]))
