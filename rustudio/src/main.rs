#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use std::path::PathBuf;

use rsblox::{ClientApp, LaunchOptions, SocialList};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut options = LaunchOptions::default();
    let mut size = [1440.0, 1000.0];
    let mut persist_window = true;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--offline" => options.offline = true,
            "--avatar" => options.avatar = true,
            "--device-preferences" => options.device_preferences = true,
            "--theme" => options.theme = Some(match args.next().as_deref() {
                Some("system") => egui::ThemePreference::System,
                Some("dark") => egui::ThemePreference::Dark,
                Some("light") => egui::ThemePreference::Light,
                _ => return Err("Expected --theme system, dark, or light".into()),
            }),
            "--avatar-user" => {
                let user: u64 = args.next().ok_or("Missing user ID")?.parse()?;
                if user == 0 { return Err("User ID must be positive".into()); }
                options.avatar_user = Some(user);
            }
            "--experience" => {
                let id: u64 = args.next().ok_or("Missing universe ID")?.parse()?;
                if id == 0 { return Err("Universe ID must be positive".into()); }
                options.experience = Some(id);
            }
            "--profile" => {
                let user: u64 = args.next().ok_or("Missing user ID")?.parse()?;
                if user == 0 { return Err("User ID must be positive".into()); }
                options.profile = Some(user);
            }
            "--profile-list" => options.profile_list = Some(match args.next().as_deref() {
                Some("connections") => SocialList::Connections,
                Some("followers") => SocialList::Followers,
                Some("following") => SocialList::Following,
                _ => return Err("Expected --profile-list connections, followers, or following".into()),
            }),
            "--login" => options.login = true,
            "--session-env" => options.session_env = Some(PathBuf::from(args.next().ok_or("Missing session env file path")?)),
            "--screenshot" => {
                persist_window = false;
                options.screenshot = Some(PathBuf::from(args.next().ok_or("Missing screenshot path")?));
            }
            "--size" => {
                persist_window = false;
                let value = args.next().ok_or("Missing WIDTHxHEIGHT")?;
                let (width, height) = value.split_once('x').ok_or("Expected WIDTHxHEIGHT")?;
                size = [width.parse()?, height.parse()?];
                if size.iter().any(|v| !f32::is_finite(*v) || *v < 480.0 || *v > 7680.0) {
                    return Err("Window dimensions must be between 480 and 7680".into());
                }
            }
            "--help" | "-h" => {
                println!("rsblox — native Rust Roblox player client\n\nUsage: rsblox [--offline] [--avatar] [--avatar-user USER_ID] [--login] [--session-env FILE] [--device-preferences] [--theme system|dark|light] [--profile USER_ID] [--profile-list connections|followers|following] [--experience UNIVERSE_ID] [--size WIDTHxHEIGHT] [--screenshot FILE.png]\n\n--session-env explicitly imports a local RSBLOX_ROBLOSECURITY assignment without keyring storage; ignored in offline/public-avatar mode.\n--avatar-user opens a read-only public avatar and does not restore a saved login.");
                return Ok(());
            }
            "--version" | "-V" => {
                println!("rsblox {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            _ => return Err(format!("Unknown option: {arg}. Use --help.").into()),
        }
    }
    if options.profile_list.is_some() && options.profile.is_none() {
        return Err("--profile-list requires --profile USER_ID".into());
    }
    let native = eframe::NativeOptions {
        persist_window,
        viewport: egui::ViewportBuilder::default()
            .with_title("rsblox")
            .with_inner_size(size)
            .with_min_inner_size([480.0, 560.0])
            .with_clamp_size_to_monitor_size(options.screenshot.is_none()),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    eframe::run_native(
        "rsblox",
        native,
        Box::new(move |cc| Ok(Box::new(ClientApp::from_creation_context(cc, options)))),
    )?;
    Ok(())
}
