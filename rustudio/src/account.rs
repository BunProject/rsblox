#[cfg(target_os = "android")]
use keyring_core as credentials;
#[cfg(not(target_os = "android"))]
use keyring as credentials;
use egui::{RichText, Vec2};
use rustudio_account::quick_login::{CONFIRM_URL, QuickLogin, QuickStatus};
use rustudio_account::Profile;
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;
use zeroize::{Zeroize, Zeroizing};

use crate::style;

pub(crate) type Result<T> = std::result::Result<T, String>;
const IDENTITY: &str = "https://users.roblox.com/v1/users/authenticated";
const KEYRING_SERVICE: &str = "rsblox";
const KEYRING_USER: &str = "roblox-session";
static STORAGE: Mutex<()> = Mutex::new(());

pub(crate) fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(25)))
        .user_agent(concat!("Mozilla/5.0 rsblox/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

fn credential_entry() -> Result<credentials::Entry> {
    credentials::Entry::new(KEYRING_SERVICE, KEYRING_USER)
        .map_err(|_| "The system keyring is unavailable.".into())
}

fn forget_saved() -> Result<()> {
    let _lock = STORAGE.lock().unwrap();
    match credential_entry()?.delete_credential() {
        Ok(()) | Err(credentials::Error::NoEntry) => Ok(()),
        Err(_) => Err("The saved login could not be removed from the system keyring. Use ‘Forget saved login’ to retry.".into()),
    }
}

fn normalize_cookie(raw: &str) -> Result<Zeroizing<String>> {
    let value = raw.trim().strip_prefix(".ROBLOSECURITY=").unwrap_or(raw.trim());
    if value.is_empty() || value.len() > 128 * 1024 || value.chars().any(|c| c.is_control() || c == ';') {
        return Err("Enter the session value only, without other cookies or line breaks.".into());
    }
    Ok(Zeroizing::new(value.to_owned()))
}

fn trusted_url(url: &str) -> bool {
    let Ok(url) = url::Url::parse(url) else { return false };
    #[cfg(test)]
    if url.scheme() == "http" && url.host_str() == Some("127.0.0.1") {
        return true;
    }
    url.scheme() == "https" && url.port_or_known_default() == Some(443)
        && url.username().is_empty() && url.password().is_none()
        && url.host_str().is_some_and(|host| host == "roblox.com" || host.ends_with(".roblox.com"))
}

pub(crate) struct RobloxSession {
    pub profile: Profile,
    names: Mutex<Option<Profile>>,
    cookie: Mutex<Zeroizing<String>>,
    csrf: Mutex<Option<String>>,
    agent: ureq::Agent,
    active: AtomicBool,
    remember: AtomicBool,
}

impl std::fmt::Debug for RobloxSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RobloxSession").field("profile", &self.profile).finish_non_exhaustive()
    }
}

impl RobloxSession {
    pub fn validate(raw: &str) -> Result<Arc<Self>> {
        Self::validate_at(raw, IDENTITY)
    }

    pub fn from_env_file(path: &std::path::Path) -> Result<Arc<Self>> {
        let raw = Zeroizing::new(std::fs::read(path)
            .map_err(|_| "Could not read the session env file.".to_string())?);
        let text = std::str::from_utf8(&raw).map_err(|_| "The session env file must use UTF-8.".to_string())?;
        Self::validate(crate::account_tool::session_value(text)?)
    }

    pub(crate) fn validate_at(raw: &str, url: &str) -> Result<Arc<Self>> {
        let session = Self {
            profile: Profile { id: 0, name: String::new(), display_name: String::new() },
            names: Mutex::new(None),
            cookie: Mutex::new(normalize_cookie(raw)?),
            csrf: Mutex::new(None),
            agent: agent(),
            active: AtomicBool::new(true),
            remember: AtomicBool::new(false),
        };
        let mut session = session;
        session.profile = crate::diagnostics::decode(session.request("GET", url, None)?, url)?;
        if session.profile.id == 0 {
            return Err("Roblox returned an invalid account ID.".into());
        }
        Ok(Arc::new(session))
    }

    pub fn names(&self) -> Profile {
        self.names.lock().unwrap().as_ref().unwrap_or(&self.profile).clone()
    }

    pub fn display(&self) -> String {
        self.names.lock().unwrap().as_ref().unwrap_or(&self.profile).display()
    }

    pub fn display_name(&self) -> String {
        self.names.lock().unwrap().as_ref().unwrap_or(&self.profile).display_name.clone()
    }

    pub fn username(&self) -> String {
        self.names.lock().unwrap().as_ref().unwrap_or(&self.profile).name.clone()
    }

    pub fn set_display_name(&self, name: &str) {
        self.names.lock().unwrap().get_or_insert_with(|| self.profile.clone()).display_name = name.to_owned();
    }

    pub fn set_names(&self, profile: Profile) {
        *self.names.lock().unwrap() = Some(profile);
    }

    #[cfg(not(target_os = "android"))]
    pub fn resume_web_session(&self, cookie: &str) -> Result<Profile> {
        let checked = Self::validate(cookie)?;
        if checked.profile.id != self.profile.id {
            return Err("The embedded page is signed in to a different account. Close it and try again.".into());
        }
        self.rotate(checked.web_cookie())?;
        Ok(checked.profile.clone())
    }

    #[cfg(not(target_os = "android"))]
    pub fn web_cookie(&self) -> Zeroizing<String> {
        Zeroizing::new(self.cookie.lock().unwrap().to_string())
    }

    pub fn remember(&self) -> Result<()> {
        let _lock = STORAGE.lock().unwrap();
        if !self.active.load(Ordering::SeqCst) {
            return Ok(());
        }
        credential_entry()?.set_secret(self.cookie.lock().unwrap().as_bytes())
            .map_err(|_| "Signed in for this session only: the system keyring could not save the login.".to_string())?;
        self.remember.store(true, Ordering::SeqCst);
        Ok(())
    }

    pub fn revoke(&self) {
        let _lock = STORAGE.lock().unwrap();
        self.active.store(false, Ordering::SeqCst);
        self.remember.store(false, Ordering::SeqCst);
    }

    fn rotate(&self, fresh: Zeroizing<String>) -> Result<()> {
        let _lock = STORAGE.lock().unwrap();
        if !self.active.load(Ordering::SeqCst) {
            return Ok(());
        }
        let mut held = self.cookie.lock().unwrap();
        if **held == *fresh {
            return Ok(());
        }
        *held = fresh;
        *self.csrf.lock().unwrap() = None;
        if self.remember.load(Ordering::SeqCst) {
            credential_entry()?.set_secret(held.as_bytes())
                .map_err(|_| "The session renewed, but the system keyring could not save it. Log in again on the next launch.".to_string())?;
        }
        Ok(())
    }

    pub fn get<T: DeserializeOwned>(&self, url: &str) -> Result<T> {
        crate::diagnostics::decode(self.request("GET", url, None)?, url)
    }

    pub fn post(&self, url: &str, body: &Value) -> Result<Value> {
        self.request("POST", url, Some(body))
    }
    pub fn patch(&self, url: &str, body: &Value) -> Result<Value> {
        self.request("PATCH", url, Some(body))
    }
    pub fn delete(&self, url: &str) -> Result<Value> {
        self.request("DELETE", url, None)
    }

    fn request(&self, method: &str, url: &str, body: Option<&Value>) -> Result<Value> {
        if !trusted_url(url) {
            return Err("Refused to send account credentials outside Roblox HTTPS endpoints.".into());
        }
        for attempt in 0..=1 {
            if !self.active.load(Ordering::SeqCst) {
                return Err("This account has signed out. Log in again to continue.".into());
            }
            let started = std::time::Instant::now();
            let token = self.csrf.lock().unwrap().clone();
            let header = Zeroizing::new(format!(".ROBLOSECURITY={}", self.cookie.lock().unwrap().as_str()));
            let request = match method {
                "GET" => self.agent.get(url).header("Cookie", header.as_str()).call(),
                _ => {
                    let mut request = match method {
                        "PATCH" => self.agent.patch(url),
                        "DELETE" => self.agent.delete(url).force_send_body(),
                        _ => self.agent.post(url),
                    }.header("Cookie", header.as_str());
                    if let Some(token) = &token {
                        request = request.header("X-CSRF-TOKEN", token);
                    }
                    match body {
                        Some(body) => request.send_json(body),
                        None => request.send_empty(),
                    }
                }
            };
            let mut response = request.map_err(|_| {
                crate::diagnostics::event("network", &format!("{method} {} transport failure", crate::diagnostics::endpoint(url)));
                "Could not reach Roblox. Check your connection and try again.".to_string()
            })?;
            let status = response.status().as_u16();
            crate::diagnostics::http(method, url, status, started.elapsed());
            let challenge = response.headers().contains_key("rblx-challenge-id");
            let fresh = response.headers().get("x-csrf-token").and_then(|value| value.to_str().ok()).map(str::to_owned);
            for value in response.headers().get_all("set-cookie") {
                let Ok(value) = value.to_str() else { continue };
                let Some(raw) = value.trim().strip_prefix(".ROBLOSECURITY=") else { continue };
                self.rotate(normalize_cookie(raw.split(';').next().unwrap_or_default())?)?;
            }
            if challenge {
                return Err("Roblox requires additional verification. Complete it on roblox.com, then retry this action.".into());
            }
            if method != "GET" && status == 403 && attempt == 0
                && fresh.as_ref().is_some_and(|fresh| !fresh.is_empty() && Some(fresh) != token.as_ref()) {
                *self.csrf.lock().unwrap() = fresh;
                continue;
            }
            if status == 401 {
                return Err("Your Roblox session expired or was rejected. Log in again.".into());
            }
            if !(200..300).contains(&status) {
                // Never echo arbitrary response bodies: authentication replies may contain secrets.
                return Err(format!("Roblox rejected this request (HTTP {status})."));
            }
            let bytes = response.body_mut().with_config().limit(8 * 1024 * 1024).read_to_vec()
                .map_err(|_| "Could not read Roblox's response.".to_string())?;
            if bytes.is_empty() {
                return Ok(Value::Null);
            }
            let value: Value = crate::diagnostics::json(&bytes, url)?;
            if value.get("success").and_then(Value::as_bool) == Some(false) {
                return Err("Roblox did not accept these changes. Refresh and try again.".into());
            }
            return Ok(value);
        }
        Err("Roblox refused the request verification token.".into())
    }
}

enum Event {
    Code(String),
    Status(String),
    Connected(Arc<RobloxSession>, bool),
    Empty,
    Failed(String),
    Storage(Result<()>),
}

pub(crate) struct Account {
    pub session: Option<Arc<RobloxSession>>,
    pub open: bool,
    pub busy: bool,
    pub error: Option<String>,
    pub status: String,
    pub code: Option<String>,
    remember: bool,
    cookie_input: String,
    generation: u64,
    stop: Arc<AtomicBool>,
    tx: mpsc::Sender<(u64, Event)>,
    rx: mpsc::Receiver<(u64, Event)>,
}

impl Account {
    pub fn new(ctx: &egui::Context, offline: bool) -> Self {
        let (tx, rx) = mpsc::channel();
        let mut account = Self {
            session: None, open: false, busy: false, error: None,
            status: String::new(), code: None, remember: true, cookie_input: String::new(),
            generation: 0, stop: Arc::new(AtomicBool::new(false)), tx, rx,
        };
        if !offline {
            account.restore(ctx);
        }
        account
    }

    fn cancel(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        self.stop = Arc::new(AtomicBool::new(false));
        self.generation += 1;
        self.busy = false;
        self.code = None;
    }

    fn restore(&mut self, ctx: &egui::Context) {
        self.cancel();
        self.busy = true;
        self.status = "Checking saved login…".into();
        let (tx, generation, ctx) = (self.tx.clone(), self.generation, ctx.clone());
        std::thread::spawn(move || {
            let result = credential_entry().and_then(|entry| match entry.get_secret() {
                Ok(bytes) => {
                    let bytes = Zeroizing::new(bytes);
                    let raw = std::str::from_utf8(&bytes).map_err(|_| "The saved login is invalid. Log in again.".to_string())?;
                    RobloxSession::validate(raw).map(|session| Event::Connected(session, true))
                }
                Err(credentials::Error::NoEntry) => Ok(Event::Empty),
                Err(_) => Err("The system keyring is unavailable. You can still sign in for this session.".into()),
            });
            let _ = tx.send((generation, result.unwrap_or_else(Event::Failed)));
            ctx.request_repaint();
        });
    }

    pub fn start(&mut self, ctx: &egui::Context) {
        self.cancel();
        self.busy = true;
        self.error = None;
        self.status = "Requesting a Roblox sign-in code…".into();
        let (tx, generation, stop, remember, ctx) = (self.tx.clone(), self.generation, self.stop.clone(), self.remember, ctx.clone());
        std::thread::spawn(move || {
            let send = |event| {
                let _ = tx.send((generation, event));
                ctx.request_repaint();
            };
            let login = || -> Result<Option<Arc<RobloxSession>>> {
                let login = QuickLogin::start().map_err(|_| "Roblox could not create a sign-in code. Try again, or use an existing session under Advanced.".to_string())?;
                if stop.load(Ordering::SeqCst) { return Ok(None) }
                send(Event::Code(login.code.clone()));
                let raw = login.wait(&|| stop.load(Ordering::SeqCst), &mut |status| {
                    send(Event::Status(match status {
                        QuickStatus::Created => "Enter the code on roblox.com.".into(),
                        QuickStatus::UserLinked(_) => "Confirm this login in your Roblox browser.".into(),
                        QuickStatus::Validated => "Validating your account…".into(),
                        QuickStatus::Cancelled => "The login was declined.".into(),
                        QuickStatus::Expired => "The code expired. Request a new code.".into(),
                    }));
                }).map_err(|_| "Roblox could not finish the sign-in. Retry, or use an existing session under Advanced.".to_string())?;
                let Some(raw) = raw.map(Zeroizing::new) else { return Ok(None) };
                if stop.load(Ordering::SeqCst) { return Ok(None) }
                RobloxSession::validate(&raw).map(Some)
            };
            match login() {
                Ok(Some(session)) if !stop.load(Ordering::SeqCst) => send(Event::Connected(session, remember)),
                Ok(_) => send(Event::Empty),
                Err(error) => send(Event::Failed(error)),
            }
        });
    }

    fn import(&mut self, ctx: &egui::Context) {
        let raw = Zeroizing::new(std::mem::take(&mut self.cookie_input));
        self.connect(ctx, self.remember, move || RobloxSession::validate(&raw));
    }

    pub fn import_env(&mut self, ctx: &egui::Context, path: std::path::PathBuf) {
        self.connect(ctx, false, move || RobloxSession::from_env_file(&path));
    }

    fn connect(&mut self, ctx: &egui::Context, remember: bool, validate: impl FnOnce() -> Result<Arc<RobloxSession>> + Send + 'static) {
        self.cancel();
        self.busy = true;
        self.error = None;
        self.status = "Validating your session with Roblox…".into();
        let (tx, generation, ctx) = (self.tx.clone(), self.generation, ctx.clone());
        std::thread::spawn(move || {
            let event = match validate() {
                Ok(session) => Event::Connected(session, remember),
                Err(error) => Event::Failed(error),
            };
            let _ = tx.send((generation, event));
            ctx.request_repaint();
        });
    }

    pub fn poll(&mut self, ctx: &egui::Context) {
        while let Ok((generation, event)) = self.rx.try_recv() {
            if generation != self.generation { continue }
            match event {
                Event::Code(code) => {
                    self.code = Some(code);
                    self.status = "Enter this code and approve rsblox on roblox.com.".into();
                }
                Event::Status(status) => self.status = status,
                Event::Connected(session, remember) => {
                    self.session = Some(session.clone());
                    self.busy = false;
                    self.code = None;
                    self.error = None;
                    self.status = format!("Signed in as {}", session.display());
                    self.open = false;
                    if remember {
                        let (tx, ctx) = (self.tx.clone(), ctx.clone());
                        std::thread::spawn(move || {
                            let _ = tx.send((generation, Event::Storage(session.remember())));
                            ctx.request_repaint();
                        });
                    }
                }
                Event::Empty => self.busy = false,
                Event::Failed(error) => { self.busy = false; self.error = Some(error); }
                Event::Storage(result) => {
                    self.error = result.err();
                    if self.error.is_some() { self.open = true; }
                }
            }
        }
        if self.busy { ctx.request_repaint_after(Duration::from_millis(250)); }
    }

    pub fn sign_out(&mut self, ctx: &egui::Context) {
        self.cancel();
        if let Some(session) = self.session.take() { session.revoke(); }
        self.error = None;
        self.status = "Signed out on this device.".into();
        let (tx, generation, ctx) = (self.tx.clone(), self.generation, ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send((generation, Event::Storage(forget_saved())));
            ctx.request_repaint();
        });
    }

    pub fn close(&mut self) {
        self.open = false;
        self.cookie_input.zeroize();
        self.cancel();
    }
    pub fn show(&mut self, ctx: &egui::Context, offline: bool) {
        if !self.open { return }
        let response = egui::Modal::new(egui::Id::new("account-dialog")).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 64.0).clamp(240.0, 460.0));
            if let Some(session) = &self.session {
                ui.label(style::bold("Your account", 26.0));
                ui.label(style::bold(session.display(), 19.0));
                ui.label(RichText::new(format!("Roblox ID: {}", session.profile.id)).color(style::colors(ui.ctx()).muted));
                if ui.button("Open Roblox profile ↗").clicked() {
                    ctx.open_url(egui::OpenUrl::new_tab(format!("https://www.roblox.com/users/{}/profile", session.profile.id)));
                }
                if ui.button("Log Out").clicked() { self.sign_out(ctx); }
            }
            if self.session.is_none() {
                ui.label(style::bold("Log in to Roblox", 26.0));
                ui.label(RichText::new("Use your browser to approve a login for rsblox. Your password stays on roblox.com.").color(style::colors(ui.ctx()).muted));
                if offline { ui.label("Offline mode: restart without --offline to log in."); }
                ui.add_enabled(!self.busy && !offline, egui::Checkbox::new(&mut self.remember, "Remember me in the system keyring"));
                if let Some(code) = &self.code {
                    ui.add_space(10.0);
                    ui.label(style::bold(code, 34.0));
                    ui.horizontal(|ui| {
                        if ui.button("Copy code").clicked() { ctx.copy_text(code.clone()); }
                        if ui.button("Open Roblox confirmation ↗").clicked() {
                            ctx.open_url(egui::OpenUrl::new_tab(CONFIRM_URL));
                        }
                    });
                }
                if self.busy {
                    ui.horizontal(|ui| { ui.spinner(); ui.label(&self.status); });
                    if ui.button("Cancel sign-in").clicked() { self.cancel(); }
                }
                if !self.busy && ui.add_enabled(!offline, egui::Button::new(style::bold("Sign in with your browser", 16.0).color(style::colors(ui.ctx()).background))
                    .fill(style::colors(ui.ctx()).text).min_size(Vec2::new(ui.available_width(), 44.0))).clicked() {
                    self.start(ctx);
                }
                ui.add_space(8.0);
                ui.collapsing("Advanced: use an existing session", |ui| {
                    ui.label(RichText::new("Only use a session from your own Roblox account. It is validated with Roblox and never written into project files.").size(13.0).color(style::colors(ui.ctx()).muted));
                    ui.add_enabled(!self.busy && !offline, egui::TextEdit::singleline(&mut self.cookie_input)
                        .password(true).hint_text(".ROBLOSECURITY session value").desired_width(f32::INFINITY));
                    if ui.add_enabled(!offline && !self.busy && !self.cookie_input.trim().is_empty(), egui::Button::new("Use session")).clicked() {
                        self.import(ctx);
                    }
                    if ui.button("Forget saved login").clicked() { self.sign_out(ctx); }
                });
            }
            if let Some(error) = &self.error { ui.label(RichText::new(error).color(egui::Color32::from_rgb(255, 174, 150))); }
            ui.add_space(8.0);
            if ui.button("Close").clicked() { self.close(); }
        });
        if response.should_close() { self.close(); }
    }
}

impl Drop for Account {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        self.cookie_input.zeroize();
        if let Some(session) = &self.session { session.revoke(); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;

    #[test]
    fn cookies_are_validated_and_credentials_never_leave_roblox() {
        assert_eq!(&**normalize_cookie(" .ROBLOSECURITY=secret ").unwrap(), "secret");
        assert!(normalize_cookie("secret\r\nOther: injected").is_err());
        assert!(normalize_cookie("secret; other=value").is_err());
        assert!(!trusted_url("https://roblox.com.attacker.test/v1/avatar"));
        assert!(!trusted_url("http://avatar.roblox.com/v1/avatar"));
        assert!(!trusted_url("https://avatar.roblox.com:444/v1/avatar"));
        assert!(trusted_url("https://avatar.roblox.com/v1/avatar"));
    }

    #[test]
    fn env_import_reads_the_real_file_and_rejects_stale_failures_without_exposing_values() {
        let path = std::env::temp_dir().join(format!("rsblox-session-{}.env", uuid::Uuid::new_v4()));
        for value in [b"RSBLOX_ROBLOSECURITY=PRIVATE_ENV_VALUE;other=value".as_slice(), b"RSBLOX_ROBLOSECURITY=PRIVATE_ENV_VALUE\xff"] {
            std::fs::write(&path, value).unwrap();
            let error = RobloxSession::from_env_file(&path).unwrap_err();
            assert!(!error.contains("PRIVATE_ENV_VALUE"));
        }
        std::fs::write(&path, "RSBLOX_ROBLOSECURITY=PRIVATE_ENV_VALUE;other=value").unwrap();
        let ctx = egui::Context::default();
        let mut account = Account::new(&ctx, true);
        account.import_env(&ctx, path.clone());
        let (generation, event) = account.rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(matches!(&event, Event::Failed(error) if !error.contains("PRIVATE_ENV_VALUE")));
        account.cancel();
        account.error = Some("Current account error".into());
        account.tx.send((generation, event)).unwrap();
        account.poll(&ctx);
        assert_eq!(account.error.as_deref(), Some("Current account error"));
        assert!(account.session.is_none());
        assert!(!crate::diagnostics::snapshot().contains("PRIVATE_ENV_VALUE"));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn csrf_rotation_redaction_and_revocation_use_the_real_http_transport() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/account", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            for index in 0..7 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(&stream);
                let mut request = String::new();
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" { break; }
                    request.push_str(&line);
                }
                let length = request.lines().find_map(|line| line.to_ascii_lowercase().strip_prefix("content-length: ").map(|value| value.parse::<usize>().unwrap())).unwrap_or(0);
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                let request = request.to_lowercase();
                assert!(request.contains("cookie: .roblosecurity="));
                if index == 3 { assert!(request.starts_with("patch ")); }
                if index >= 4 {
                    assert!(request.starts_with("delete "));
                    assert!(body.is_empty());
                    assert!(!request.contains("content-type:"));
                }
                let (status, headers, body) = match index {
                    0 => ("200 OK", "Set-Cookie: .ROBLOSECURITY=rotated-secret; Secure\r\n", r#"{"id":7,"name":"test","displayName":"Test"}"#),
                    1 => ("403 Forbidden", "x-csrf-token: csrf-test\r\n", "{}"),
                    4 => ("403 Forbidden", "x-csrf-token: csrf-delete\r\n", "{}"),
                    5 | 6 => {
                        assert!(request.contains("x-csrf-token: csrf-delete"));
                        assert!(request.contains(".roblosecurity=rotated-secret"));
                        let body = match index { 5 => r#"{"success":true}"#, _ => r#"{"success":false}"# };
                        ("200 OK", "", body)
                    }
                    _ => {
                        assert!(request.contains("x-csrf-token: csrf-test"));
                        assert!(request.contains(".roblosecurity=rotated-secret"));
                        ("200 OK", "", r#"{"success":true}"#)
                    }
                };
                write!(stream, "HTTP/1.1 {status}\r\n{headers}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            }
        });
        let session = RobloxSession::validate_at("initial-secret", &url).unwrap();
        assert_eq!(session.profile.id, 7);
        assert!(!format!("{session:?}").contains("secret"));
        assert_eq!(session.post(&url, &json!({})).unwrap()["success"], true);
        assert_eq!(session.patch(&url, &json!({"name":"Test"})).unwrap()["success"], true);
        assert_eq!(session.delete(&url).unwrap()["success"], true);
        assert!(session.delete(&url).unwrap_err().contains("did not accept"));
        assert!(session.delete("https://example.com/favorite").unwrap_err().contains("outside Roblox HTTPS"));
        session.revoke();
        assert!(session.get::<Value>(&url).unwrap_err().contains("signed out"));
        server.join().unwrap();
        let log = crate::diagnostics::snapshot();
        for secret in ["initial-secret", "rotated-secret", "csrf-test", "csrf-delete"] { assert!(!log.contains(secret)); }
    }

    #[test]
    fn canceled_login_events_cannot_replace_an_account() {
        let ctx = egui::Context::default();
        let mut account = Account::new(&ctx, true);
        let generation = account.generation;
        account.cancel();
        account.tx.send((generation, Event::Code("STALE".into()))).unwrap();
        account.poll(&ctx);
        assert!(account.code.is_none());
        assert!(account.session.is_none());
    }
    #[test]
    #[ignore = "creates an expiring Roblox login challenge; never approves a login"]
    fn live_browser_login_challenge() {
        let login = QuickLogin::start().unwrap();
        assert!(!login.code.is_empty());
    }
}
