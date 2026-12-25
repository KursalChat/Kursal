use tauri::plugin::{Builder, TauriPlugin};
use tauri::{Manager, Url, Wry};

pub fn init() -> TauriPlugin<Wry> {
    Builder::new("navigation-guard")
        .on_navigation(|webview, url| {
            let allowed =
                is_app_url(url) || is_dev_url(url, webview.config().build.dev_url.as_ref());
            if !allowed {
                log::warn!("[webview] blocked a navigation out of the app");
            }
            allowed
        })
        .build()
}

fn is_app_url(url: &Url) -> bool {
    if url.port().is_some() {
        return false;
    }
    if cfg!(any(target_os = "windows", target_os = "android")) {
        matches!(url.scheme(), "http" | "https") && url.host_str() == Some("tauri.localhost")
    } else {
        url.scheme() == "tauri" && url.host_str() == Some("localhost")
    }
}

fn is_dev_url(url: &Url, dev_url: Option<&Url>) -> bool {
    tauri::is_dev() && dev_url.is_some_and(|dev| dev.origin() == url.origin())
}
