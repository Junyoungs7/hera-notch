#!/bin/sh
# 맥 컴파일 확인(링크 없음): sh scripts/mac-check/check.sh  — Rust 코드가 macOS 에서 컴파일되는지만 본다
D=$(cd "$(dirname "$0")" && pwd -W 2>/dev/null || pwd)
cd "$(dirname "$0")/../../src-tauri" || exit 1
export CC_x86_64_apple_darwin="$D/fakecc.cmd" AR_x86_64_apple_darwin="C:/Program Files/LLVM/bin/llvm-ar.exe" CARGO_BUILD_JOBS=4
exec cargo check --lib --target x86_64-apple-darwin
