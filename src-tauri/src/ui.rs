// 창 핸들이 필요한 작은 도우미들. Windows = Win32, 그 외(맥 빌드 준비) = 가능한 Tauri API 또는 아무것도 안 함.
use tauri::WebviewWindow;

#[cfg(windows)]
mod imp {
    use super::*;

    /// 상주·오버레이 웹뷰는 저메모리 모드
    pub fn low_memory(win: &WebviewWindow) -> tauri::Result<()> {
        win.with_webview(|wv| unsafe {
            use webview2_com::Microsoft::Web::WebView2::Win32::{ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW};
            use windows::core::Interface;
            if let Ok(w) = wv.controller().CoreWebView2().and_then(|c| c.cast::<ICoreWebView2_19>()) {
                let _ = w.SetMemoryUsageTargetLevel(COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW);
            }
        })
    }

    /// 웹뷰 프로세스가 죽으면 되살린다: 렌더러(모든 창이 하나를 같이 씀 — BROWSER_ARGS) 꺼짐 · 응답 없음 → 그 창 다시 읽기,
    /// WebView2 브라우저 프로세스 꺼짐(모든 창이 죽음) → 앱 다시 시작. 이유는 crash.log
    pub fn revive_on_crash(win: &WebviewWindow) -> tauri::Result<()> {
        use tauri::Manager;
        let (app, label) = (win.app_handle().clone(), win.label().to_string());
        win.with_webview(move |wv| unsafe {
            use webview2_com::Microsoft::Web::WebView2::Win32::*;
            let Ok(core) = wv.controller().CoreWebView2() else { return };
            let handler = webview2_com::ProcessFailedEventHandler::create(Box::new(move |sender, args| {
                let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
                if let Some(a) = args {
                    let _ = a.ProcessFailedKind(&mut kind);
                }
                crate::log_to("crash.log", &format!("webview {label}: process failed kind {}", kind.0));
                if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED {
                    app.restart();
                } else if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED || kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE {
                    if let Some(s) = sender {
                        let _ = s.Reload();
                    }
                }
                Ok(())
            }));
            let mut token = 0i64;
            let _ = core.add_ProcessFailed(&handler, &mut token);
        })
    }

    pub fn hwnd(win: &WebviewWindow) -> isize {
        win.hwnd().map_or(0, |h| h.0 as isize)
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    // 맥 포팅 시 채울 곳: docs/mac-port.md (NSPanel 비활성 창·레벨)
    pub fn low_memory(_: &WebviewWindow) -> tauri::Result<()> {
        Ok(())
    }
    pub fn revive_on_crash(_: &WebviewWindow) -> tauri::Result<()> {
        Ok(()) // 맥 WKWebView: 맥 단계에서 webViewWebContentProcessDidTerminate
    }
    pub fn hwnd(_: &WebviewWindow) -> isize {
        0
    }
}

pub use imp::*;
