use std::num::NonZeroU64;
use std::path::PathBuf;

use crate::account::RobloxSession;

pub(crate) fn session_value(input: &str) -> Result<&str, String> {
    let mut entries = input.trim_start_matches('\u{feff}').lines().map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'));
    let entry = entries.next().ok_or("The session env file needs RSBLOX_ROBLOSECURITY=value.")?;
    if entries.next().is_some() {
        return Err("The session env file must contain one RSBLOX_ROBLOSECURITY assignment only.".into());
    }
    let (key, value) = entry.strip_prefix("export ").unwrap_or(entry).split_once('=')
        .ok_or("The session env file needs RSBLOX_ROBLOSECURITY=value.")?;
    if key.trim() != "RSBLOX_ROBLOSECURITY" {
        return Err("The session env file needs the RSBLOX_ROBLOSECURITY key.".into());
    }
    let value = value.trim();
    if value.starts_with(['\'', '"']) {
        let quote = &value[..1];
        return value.strip_prefix(quote).and_then(|value| value.strip_suffix(quote))
            .ok_or_else(|| "The session env value has an unmatched quote.".into());
    }
    Ok(value)
}

/// Run the explicit, read-only local account command. Never stores the session.
pub fn run(args: impl Iterator<Item = String>) -> Result<(), String> {
    enum Command {
        Check, AvatarPreview, Get(String), Profile { user: Option<NonZeroU64>, essential: bool },
        #[cfg(not(target_os = "android"))]
        PhotoAvatar(Option<NonZeroU64>),
    }
    let mut args = args.peekable();
    let path = match args.peek().map(String::as_str) {
        Some("--env-file") => {
            args.next();
            PathBuf::from(args.next().ok_or("Missing --env-file path.")?)
        }
        _ => PathBuf::from(".env"),
    };
    let action = args.next().unwrap_or_else(|| "check".into());
    let command = match action.as_str() {
        "--help" | "-h" => {
            println!("Usage: rsblox-account [--env-file FILE] [check | avatar-preview | photo-avatar [EMOTE_ID] | get HTTPS_URL | profile [USER_ID] | profile-details [USER_ID]]\n\nReads a literal RSBLOX_ROBLOSECURITY assignment from .env, validates the account with Roblox, then prints JSON. Profile and avatar-preview commands are read-only POST queries. Desktop photo-avatar prepares native avatar resources and optionally poses an equipped emote's original thumbnail keyframe, and prints pose/camera calculations rather than an image. No account mutations or keyring storage are performed.");
            return Ok(());
        }
        "check" => Command::Check,
        "avatar-preview" => Command::AvatarPreview,
        #[cfg(not(target_os = "android"))]
        "photo-avatar" => Command::PhotoAvatar(args.next().map(|value| value.parse()).transpose()
            .map_err(|_| "Expected a positive numeric emote asset ID.")?),
        "get" => Command::Get(args.next().ok_or("Missing Roblox HTTPS URL.")?),
        "profile" | "profile-details" => Command::Profile {
            user: args.next().map(|value| value.parse()).transpose()
                .map_err(|_| "Expected a positive numeric Profile user ID.")?,
            essential: action == "profile",
        },
        _ => return Err("Unknown account command. Use --help.".into()),
    };
    if args.next().is_some() { return Err("Unexpected account command argument. Use --help.".into()); }
    let session = RobloxSession::from_env_file(&path)?;
    let output = match command {
        Command::Check => serde_json::json!({"id": session.profile.id, "name": session.username(), "displayName": session.display_name()}),
        Command::AvatarPreview => {
            let avatar = crate::avatar_api::avatar(&session)?;
            serde_json::json!({
                "threeDimensional": session.post("https://avatar.roblox.com/v1/avatar/render", &avatar.render_body("3d"))?,
                "twoDimensional": session.post("https://avatar.roblox.com/v1/avatar/render", &avatar.render_body("2d"))?,
            })
        }
        #[cfg(not(target_os = "android"))]
        Command::PhotoAvatar(emote) => {
            let prepared = crate::avatar_photo_assets::prepare(&session)?;
            let animation = emote.map(|id| {
                if !prepared.emotes.iter().any(|emote| emote.asset_id == id.get()) { return Err("Choose an equipped emote for this avatar.".to_string()); }
                crate::avatar_photo_assets::animation(&session, id.get())
            }).transpose()?;
            let mut scene = crate::avatar_photo_scene::Scene::new(prepared)?;
            let pose = scene.pose(animation.as_ref());
            let framing = scene.closeup(&crate::avatar_photo_scene::Cutout { viewport_height: 600.0, top: 60.0, diameter: 300.0 }, 1.0, 0.0);
            serde_json::json!({
                "modelInstances":scene.avatar.doc.dom.descendants_of(scene.avatar.model).count(),
                "nativeJoints":rustudio_engine::rig::Rig::read(&scene.avatar.doc, scene.avatar.model).joints.len(),
                "equippedEmotes":scene.avatar.emotes.len(),
                "animationInstances":animation.as_ref().map(|clip| clip.dom.descendants().count()),
                "thumbnailFrame":animation.as_ref().map(|clip| clip.frame_index),
                "thumbnailTime":animation.as_ref().map(|clip| clip.time),
                "pose":pose,
                "closeup":{"viewportHeight":600,"cutoutTop":60,"cutoutDiameter":300,
                    "fieldOfView":framing.field_of_view_deg,"cutoutFieldOfView":framing.cutout_field_of_view_deg,
                    "distance":framing.distance,"cameraPosition":framing.camera.pos.to_array(),
                    "cameraRotation":framing.camera.rot.to_cols_array(),"focus":framing.focus.to_array()},
                "accountWrites":false,
            })
        }
        Command::Get(url) => session.get::<serde_json::Value>(&url)?,
        Command::Profile { user, essential } => session.post(
            "https://apis.roblox.com/profile-platform-api/v1/profiles/get",
            &crate::profile::platform_body(user.map(NonZeroU64::get).unwrap_or(session.profile.id), essential),
        )?,
    };
    println!("{}", serde_json::to_string_pretty(&output).map_err(|_| "Could not format the account response.")?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_env_is_literal_and_errors_do_not_echo_credentials() {
        for input in [
            "RSBLOX_ROBLOSECURITY=local-test-session==",
            "\u{feff}# local file\r\nexport RSBLOX_ROBLOSECURITY = 'local-test-session=='\r\n",
            "RSBLOX_ROBLOSECURITY=\"local-test-session==\"",
        ] {
            assert_eq!(session_value(input).unwrap(), "local-test-session==");
        }
        assert_eq!(session_value("RSBLOX_ROBLOSECURITY='$NOT_EXPANDED'\n").unwrap(), "$NOT_EXPANDED");
        for input in [
            "PRIVATE_TEST_VALUE",
            "PRIVATE_TEST_VALUE=secret",
            "RSBLOX_ROBLOSECURITY=PRIVATE_TEST_VALUE\nRSBLOX_ROBLOSECURITY=duplicate",
            "RSBLOX_ROBLOSECURITY='PRIVATE_TEST_VALUE",
            "RSBLOX_ROBLOSECURITY=\"PRIVATE_TEST_VALUE'",
        ] {
            assert!(!session_value(input).unwrap_err().contains("PRIVATE_TEST_VALUE"));
        }
        for args in [vec!["PRIVATE_TEST_VALUE"], vec!["check", "PRIVATE_TEST_VALUE"], vec!["avatar-preview", "PRIVATE_TEST_VALUE"], vec!["profile", "PRIVATE_TEST_VALUE"], vec!["photo-avatar", "PRIVATE_TEST_VALUE"]] {
            assert!(!run(args.into_iter().map(str::to_owned)).unwrap_err().contains("PRIVATE_TEST_VALUE"));
        }
    }
}
