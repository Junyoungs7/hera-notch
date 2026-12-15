# 맥 컴파일 확인 전용 가짜 C 컴파일러: 윈도우엔 맥 SDK 헤더가 없어 ring · objc2 빌드 스크립트가 멈춘다.
# cargo check 는 링크하지 않으므로 출력 자리(-o 경로 · cc 가 msvc 로 오인하면 -Fo경로)에 빈 파일만 만든다. 맥에서 진짜 빌드는 진짜 clang.
import sys
a = sys.argv[1:]
outs = [a[i + 1] for i, x in enumerate(a[:-1]) if x == "-o"] + [x[3:] for x in a if x.startswith(("-Fo", "/Fo"))]
for o in outs:
    open(o, "wb").close()
if "-E" in a:
    print("")
