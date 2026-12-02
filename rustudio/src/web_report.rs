use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
use crate::account::{Result, RobloxSession};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Purpose { Report(u64), Username, Inventory(u64), Favorites(u64) }

pub(crate) struct ProfileBrowser {
    pub session: Arc<RobloxSession>,
    pub purpose: Purpose,
    address: String,
    title: &'static str,
    view: Option<wry::WebView>,
    bounds: Option<egui::Rect>,
    presentation: Option<(egui::Rect, bool)>,
    loading: Arc<AtomicBool>,
    close: Arc<AtomicBool>,
    error: Option<String>,
    failure_tx: std::sync::mpsc::Sender<()>,
    failure_rx: std::sync::mpsc::Receiver<()>,
}

fn trusted(address: &str) -> bool {
    let Ok(url) = url::Url::parse(address) else { return false; };
    url.scheme() == "https" && url.port_or_known_default() == Some(443)
        && url.username().is_empty() && url.password().is_none()
        && matches!(url.host_str(), Some("www.roblox.com" | "web.roblox.com" | "roblox.com"))
}

pub(crate) fn pump() {
    #[cfg(target_os = "linux")]
    if gtk::is_initialized_main_thread() { gtk::main_iteration_do(false); }
}

impl ProfileBrowser {
    pub fn new(purpose: Purpose, session: Arc<RobloxSession>) -> Self {
        let (failure_tx, failure_rx) = std::sync::mpsc::channel();
        let (title, address) = match purpose {
            Purpose::Report(user) => ("Report", format!("https://www.roblox.com/abusereport/userprofile?id={user}")),
            Purpose::Username => ("Username", "https://www.roblox.com/my/account#!/info?changeusername".to_owned()),
            Purpose::Inventory(user) => ("Inventory", format!("https://www.roblox.com/users/{user}/inventory")),
            Purpose::Favorites(user) => ("Favorites", format!("https://www.roblox.com/users/{user}/favorites#!/places")),
        };
        Self { session, purpose, address, title, view: None, bounds: None, presentation: None,
            loading: Arc::new(AtomicBool::new(true)), close: Arc::new(AtomicBool::new(false)), error: None, failure_tx, failure_rx }
    }

    pub fn session_cookie(&self) -> Result<zeroize::Zeroizing<String>> {
        self.view.as_ref().ok_or("Could not read the embedded page's sign-in session.")?
            .cookies_for_url("https://www.roblox.com")
            .map_err(|_| "Could not read the embedded page's sign-in session.")?
            .into_iter().find(|cookie| cookie.name() == ".ROBLOSECURITY")
            .map(|cookie| zeroize::Zeroizing::new(cookie.value().to_owned()))
            .ok_or_else(|| "The embedded page is no longer signed in. Log in again and retry.".into())
    }

    pub fn closed(&self) -> bool { self.close.load(Ordering::SeqCst) }

    pub fn show(&mut self, ui: &mut egui::Ui) -> bool {
        let mut back = false;
        ui.horizontal(|ui| {
            back = ui.button("‹ Back").clicked();
            ui.label(crate::style::bold(self.title, 24.0));
            if self.loading.load(Ordering::SeqCst) && self.error.is_none() { ui.spinner(); }
        });
        if let Some(error) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
            if ui.button("Retry").clicked() { self.error = None; }
        }
        self.bounds = Some(ui.available_rect_before_wrap());
        ui.allocate_rect(self.bounds.unwrap(), egui::Sense::hover());
        back
    }

    fn create_view(&self, frame: &eframe::Frame, ctx: &egui::Context, bounds: egui::Rect) -> Result<wry::WebView> {
        #[cfg(target_os = "linux")]
        {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            if !matches!(frame.window_handle().map(|handle| handle.as_raw()), Ok(RawWindowHandle::Xlib(_) | RawWindowHandle::Xcb(_))) {
                return Err("This embedded page requires an X11 window.".into());
            }
            gtk::init().map_err(|_| "Could not initialize the embedded page.")?;
        }
        let close = self.close.clone();
        let loading = self.loading.clone();
        let repaint = ctx.clone();
        let builder = wry::WebViewBuilder::new()
            .with_incognito(true)
            .with_devtools(false)
            .with_navigation_handler(|address| trusted(&address))
            .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
            .with_initialization_script("window.addEventListener('keydown', function(e) { if (e.key === 'Escape') { e.preventDefault(); window.ipc.postMessage('close'); } });")
            .with_ipc_handler(move |request| {
                if trusted(&request.uri().to_string()) && request.body() == "close" {
                    close.store(true, Ordering::SeqCst);
                    repaint.request_repaint();
                }
            })
            .with_on_page_load_handler({
                let ctx = ctx.clone();
                move |event, address| {
                    if !trusted(&address) { return; }
                    loading.store(matches!(event, wry::PageLoadEvent::Started), Ordering::SeqCst);
                    ctx.request_repaint();
                }
            })
            .with_bounds(self.native_bounds(ctx, bounds));
        #[cfg(target_os = "windows")]
        let builder = {
            use wry::WebViewBuilderExtWindows;
            builder.with_profile_name(format!("rsblox-{}", uuid::Uuid::new_v4()))
        };
        let view = builder.build_as_child(frame)
            .map_err(|_| "Could not open the embedded page. Check that the system WebView runtime is installed.")?;
        #[cfg(target_os = "windows")]
        {
            use windows_core::Interface;
            use wry::WebViewExtWindows;
            use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_13;
            let mut private = windows_core::BOOL::default();
            unsafe {
                view.webview().cast::<ICoreWebView2_13>()
                    .and_then(|webview| webview.Profile())
                    .and_then(|profile| profile.IsInPrivateModeEnabled(&mut private))
            }.map_err(|_| "Update the WebView2 runtime to open this page privately.")?;
            if !private.as_bool() { return Err("A private WebView2 session is required to open this page.".into()); }
        }
        #[cfg(target_os = "linux")]
        {
            use gtk::prelude::*;
            use webkit2gtk::{WebViewExt, NetworkError};
            use wry::WebViewExtUnix;
            let close = self.close.clone();
            let repaint = ctx.clone();
            view.webview().connect_key_press_event(move |_, event| {
                if event.keyval() == gtk::gdk::keys::constants::Escape {
                    close.store(true, Ordering::SeqCst);
                    repaint.request_repaint();
                    return gtk::glib::Propagation::Stop;
                }
                gtk::glib::Propagation::Proceed
            });
            let failure = self.failure_tx.clone();
            let repaint = ctx.clone();
            view.webview().connect_load_failed(move |_, _, _, error| {
                if error.matches(NetworkError::Cancelled) { return false; }
                let _ = failure.send(());
                repaint.request_repaint();
                true
            });
        }
        #[cfg(target_os = "windows")]
        {
            use wry::WebViewExtWindows;
            use webview2_com::{AcceleratorKeyPressedEventHandler, NavigationCompletedEventHandler};
            use webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED;
            let close = self.close.clone();
            let repaint = ctx.clone();
            let mut token = 0;
            unsafe {
                view.controller().add_AcceleratorKeyPressed(&AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                    if let Some(args) = args {
                        let mut key = 0;
                        args.VirtualKey(&mut key)?;
                        if key == 27 {
                            args.SetHandled(true)?;
                            close.store(true, Ordering::SeqCst);
                            repaint.request_repaint();
                        }
                    }
                    Ok(())
                })), &mut token)
            }.map_err(|_| "Could not connect the embedded page's keyboard controls.")?;
            let failure = self.failure_tx.clone();
            let repaint = ctx.clone();
            unsafe {
                view.webview().add_NavigationCompleted(&NavigationCompletedEventHandler::create(Box::new(move |_, args| {
                    if let Some(args) = args {
                        let mut success = windows_core::BOOL::default();
                        args.IsSuccess(&mut success)?;
                        let mut status = Default::default();
                        args.WebErrorStatus(&mut status)?;
                        if !success.as_bool() && status != COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED {
                            let _ = failure.send(());
                            repaint.request_repaint();
                        }
                    }
                    Ok(())
                })), &mut token)
            }.map_err(|_| "Could not connect the embedded page's loading state.")?;
        }
        Ok(view)
    }

    fn create(&self, frame: &eframe::Frame, ctx: &egui::Context, bounds: egui::Rect) -> Result<wry::WebView> {
        let view = self.create_view(frame, ctx, bounds)?;
        let secret = self.session.web_cookie();
        let cookie = wry::cookie::Cookie::build((".ROBLOSECURITY", secret.as_str()))
            .domain(".roblox.com").path("/").secure(true).http_only(true)
            .same_site(wry::cookie::SameSite::Lax).build();
        view.set_cookie(&cookie).map_err(|_| "Could not sign in to the embedded page.")?;
        view.load_url(&self.address).map_err(|_| "Could not load the embedded page.")?;
        Ok(view)
    }

    fn native_bounds(&self, ctx: &egui::Context, bounds: egui::Rect) -> wry::Rect {
        let scale = f64::from(ctx.pixels_per_point());
        wry::Rect {
            position: wry::dpi::PhysicalPosition::new(f64::from(bounds.min.x) * scale, f64::from(bounds.min.y) * scale).into(),
            size: wry::dpi::PhysicalSize::new(f64::from(bounds.width()) * scale, f64::from(bounds.height()) * scale).into(),
        }
    }

    pub fn update(&mut self, frame: &eframe::Frame, ctx: &egui::Context, visible: bool) {
        if self.failure_rx.try_recv().is_ok() {
            self.error = Some("Could not load the embedded page. Check your connection and try again.".into());
            self.loading.store(false, Ordering::SeqCst);
            self.view = None;
            self.presentation = None;
            ctx.request_repaint();
        }
        let Some(bounds) = self.bounds else { return; };
        if visible && self.view.is_none() && self.error.is_none() {
            match self.create(frame, ctx, bounds) {
                Ok(view) => self.view = Some(view),
                Err(error) => { self.loading.store(false, Ordering::SeqCst); self.error = Some(error); ctx.request_repaint(); }
            }
        }
        if let Some(view) = &self.view && self.presentation != Some((bounds, visible)) {
            let result = view.set_visible(visible).and_then(|()| {
                if !visible { view.focus_parent()?; }
                view.set_bounds(self.native_bounds(ctx, bounds))
            });
            self.presentation = Some((bounds, visible));
            if result.is_err() {
                self.error = Some("Could not display the embedded page.".into());
                self.loading.store(false, Ordering::SeqCst);
                self.view = None;
                self.presentation = None;
                ctx.request_repaint();
            }
        }
        if visible { ctx.request_repaint_after(std::time::Duration::from_millis(16)); }
    }
}

#[cfg(test)]
mod tests {
    use super::trusted;

    #[test]
    fn report_navigation_accepts_only_the_original_https_site() {
        for url in ["https://www.roblox.com/abusereport/userprofile?id=1", "https://web.roblox.com/login", "https://www.roblox.com/ja/login", "https://roblox.com/"] {
            assert!(trusted(url), "{url}");
        }
        for url in ["http://www.roblox.com/", "https://www.roblox.com.evil.test/", "https://evil.test/", "file:///tmp/private", "javascript:alert(1)", "https://www.roblox.com:444/", "https://user:password@www.roblox.com/", "https://arbitrary.roblox.com/"] {
            assert!(!trusted(url), "{url}");
        }
    }
}
