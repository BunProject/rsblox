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
    enum Command { Check, Get(String), Profile { user: Option<NonZeroU64>, essential: bool } }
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
            println!("Usage: rsblox-account [--env-file FILE] [check | get HTTPS_URL | profile [USER_ID] | profile-details [USER_ID]]\n\nReads a literal RSBLOX_ROBLOSECURITY assignment from .env, validates the account with Roblox, then prints JSON. Profile commands are read-only POST queries; no account mutations or keyring storage are performed.");
            return Ok(());
        }
        "check" => Command::Check,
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
        Command::Get(url) => session.get::<serde_json::Value>(&url)?,
        Command::Profile { user, essential } => session.post(
            "https://apis.roblox.com/profile-platform-api/v1/profiles/get",
            &serde_json::json!({
                "profileId": user.map(NonZeroU64::get).unwrap_or(session.profile.id),
                "profileType": "User",
                "components": [
                    {"component": "UserProfileHeader"}, {"component": "About"}, {"component": "Actions"},
                    {"component": "CurrentlyWearing"}, {"component": "Experiences"}, {"component": "ProfileBackground"}
                ],
                "includeComponentOrdering": true,
                "onlyEssentialComponents": essential
            }),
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
        for args in [vec!["PRIVATE_TEST_VALUE"], vec!["check", "PRIVATE_TEST_VALUE"], vec!["profile", "PRIVATE_TEST_VALUE"]] {
            assert!(!run(args.into_iter().map(str::to_owned)).unwrap_err().contains("PRIVATE_TEST_VALUE"));
        }
    }
}
