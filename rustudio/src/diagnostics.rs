use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};
use serde::de::DeserializeOwned;
use serde_json::Value;
use crate::account::Result;

static EVENTS: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());

// Callers record protocol facts, never request/response bodies, headers or credentials.
pub(crate) fn event(component: &str, message: &str) {
    let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
    let mut events = EVENTS.lock().unwrap();
    if events.len() == 2000 { events.pop_front(); }
    events.push_back(format!("{timestamp} [{component}] {message}"));
}

pub(crate) fn endpoint(address: &str) -> String {
    let Ok(url) = url::Url::parse(address) else { return "invalid-url".into() };
    if let Some(host) = url.host_str()
        && (host.ends_with(".rbxcdn.com") || host == "contentdelivery.roblox.com") {
        return format!("{host}/<resource>");
    }
    for prefix in ["/games-autocomplete/v1/get-suggestion/", "/games-autocomplete/v2/get-suggestion/"] {
        if url.host_str() == Some("apis.roblox.com") && url.path().starts_with(prefix) {
            return format!("apis.roblox.com{prefix}<query>");
        }
    }
    let path = url.path_segments().into_iter().flatten().map(|part| {
        if part.len() > 40 || part.bytes().all(|b| b.is_ascii_digit()) { return "<id>" }
        part
    }).collect::<Vec<_>>().join("/");
    format!("{}/{}", url.host_str().unwrap_or("unknown-host"), path)
}

pub(crate) fn http(method: &str, address: &str, status: u16, elapsed: std::time::Duration) {
    event("http", &format!("{method} {} status={status} elapsed_ms={}", endpoint(address), elapsed.as_millis()));
}

pub(crate) fn json<T: DeserializeOwned>(bytes: &[u8], address: &str) -> Result<T> {
    let value: Value = serde_json::from_slice(bytes).map_err(|error| {
        event("json", &format!("{} invalid JSON at {}:{}", endpoint(address), error.line(), error.column()));
        "Roblox returned an invalid JSON response.".to_string()
    })?;
    decode(value, address)
}
pub(crate) fn decode<T: DeserializeOwned>(value: Value, address: &str) -> Result<T> {
    serde_path_to_error::deserialize(&value).map_err(|error| {
        let fields = "MorePageContent Navigation Action renameFriendsToConnections _id id name displayName data pageItems PageItems nextCursor NextCursor nextPageCursor previousPageCursor assets assetType meta order puffiness playerAvatarType scales scale bodyColor3s headColor3 torsoColor3 leftArmColor3 rightArmColor3 leftLegColor3 rightLegColor3 height width head depth proportion bodyType min max increment wearableAssetTypes playerAvatarTypes bodyColorsPalette brickColorId hexColor number value userPresences userId userPresenceType lastLocation gameId placeId universeId targetId imageUrl state obj mtl textures sorts topic topicId treatmentType recommendationList contentType contentId contentMetadata nextPageToken games rootPlaceId creator playing visits maxPlayers description genre created updated price upVotes downVotes count status statuses paginationToken outfits outfitType isEditable userOutfitId";
        let mut path = String::new();
        let mut received = &value;
        for segment in error.path() {
            match segment {
                serde_path_to_error::Segment::Seq { index } => {
                    path.push_str(&format!("[{index}]"));
                    received = received.get(index).unwrap_or(&Value::Null);
                }
                serde_path_to_error::Segment::Map { key } => {
                    if !path.is_empty() { path.push('.'); }
                    // Struct fields are useful; arbitrary server dictionary keys are not safe to export.
                    path.push_str(match fields.split_ascii_whitespace().find(|field| field == key) { Some(field) => field, None => "<key>" });
                    received = received.get(key).unwrap_or(&Value::Null);
                }
                _ => path.push('?'),
            }
        }
        if path.is_empty() { path.push_str("<root>"); }
        let kind = match received { Value::Null => "null/missing", Value::Bool(_) => "boolean", Value::Number(_) => "number", Value::String(_) => "string", Value::Array(_) => "array", Value::Object(_) => "object" };
        if let Some(field) = error.inner().to_string().strip_prefix("missing field `").and_then(|text| text.strip_suffix('`'))
            && fields.split_ascii_whitespace().any(|known| known == field) {
            path.push_str(&format!(".missing:{field}"));
        }
        let model = std::any::type_name::<T>();
        let route = endpoint(address);
        // serde's Display error can contain the rejected string value. Do not record it.
        let message = format!("Response format mismatch: {route}; model={model}; field={path}; received={kind}");
        event("schema", &message);
        format!("Roblox returned an unexpected response format ({route}, field {path}). Export the log from Settings for details.")
    })
}

pub(crate) fn snapshot() -> String {
    let header = format!("rsblox {} diagnostics · {}/{}\n", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH);
    header + &EVENTS.lock().unwrap().iter().cloned().collect::<Vec<_>>().join("\n") + "\n"
}

#[cfg(not(target_os = "android"))]
pub(crate) fn export() -> Result<String> {
    let name = format!("rsblox-log-{}.txt", SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs());
    let Some(path) = rfd::FileDialog::new().set_title("Export log").add_filter("Text log", &["txt"]).set_file_name(name).save_file() else {
        return Ok("Export canceled.".into());
    };
    save(&path)?;
    Ok(format!("Log exported to {}", path.display()))
}

#[cfg(any(not(target_os = "android"), test))]
fn save(path: &std::path::Path) -> Result<()> {
    std::fs::write(path, snapshot()).map_err(|_| "Could not save the log to that location.".into())
}

#[cfg(target_os = "android")]
pub(crate) fn export(app: Option<android_activity::AndroidApp>) -> Result<String> {
    let app = app.ok_or("Android activity is unavailable for log export.")?;
    // ndk-context contains Application, not the Activity that owns exportLog.
    // Retain AndroidApp while the worker borrows its Activity global reference.
    let vm = unsafe { jni::JavaVM::from_raw(app.vm_as_ptr().cast()) }
        .map_err(|_| "Could not access Android log export.".to_string())?;
    let mut env = vm.attach_current_thread()
        .map_err(|_| "Could not attach Android log export.".to_string())?;
    let activity = unsafe { jni::objects::JObject::from_raw(app.activity_as_ptr().cast()) };
    call_android_export(&mut env, &activity, &snapshot())?;
    Ok("Choose where to export the log.".into())
}

#[cfg(any(target_os = "android", test))]
fn call_android_export(env: &mut jni::JNIEnv<'_>, activity: &jni::objects::JObject<'_>, text: &str) -> Result<()> {
    let result: jni::errors::Result<()> = env.with_local_frame(8, |env| {
        let text = env.new_string(text)?;
        env.call_method(activity, "exportLog", "(Ljava/lang/String;)V", &[jni::objects::JValue::Object(text.as_ref())])?;
        Ok(())
    });
    if result.is_ok() { return Ok(()) }
    // Returning Rust Err alone leaves a Java exception pending on this native thread.
    env.exception_clear().map_err(|_| "Could not clear the Android export exception.".to_string())?;
    event("export", "Android log export JNI call failed; Java exception cleared");
    Err("Could not open Android log export.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failed_android_export_clears_the_real_jvm_exception() {
        let args = jni::InitArgsBuilder::new()
            .version(jni::JNIVersion::V8)
            .option("-Xmx32m")
            .build().unwrap();
        let vm = jni::JavaVM::new(args).unwrap();
        let mut env = vm.attach_current_thread().unwrap();
        // A real object without exportLog reproduces the failed method lookup, not a mock JNI environment.
        let object = env.new_object("java/lang/Object", "()V", &[]).unwrap();
        assert!(call_android_export(&mut env, &object, "diagnostics").is_err());
        assert!(!env.exception_check().unwrap());
        assert!(env.call_method(&object, "hashCode", "()I", &[]).is_ok());
    }
    #[test]
    fn schema_diagnostics_and_export_exclude_response_values_and_url_secrets() {
        #[derive(serde::Deserialize)] struct User { _id: u64 }
        let error = decode::<User>(serde_json::json!({"_id":"PRIVATE_RESPONSE_SECRET", "cookie":"COOKIE_SECRET"}),
            "https://users.roblox.com/v1/users/123?cookie=QUERY_SECRET").err().unwrap();
        assert!(error.contains("field _id"));
        let _: Result<std::collections::BTreeMap<String, u64>> = decode(serde_json::json!({"PRIVATE_MAP_KEY":"PRIVATE_MAP_VALUE"}), "https://avatar.roblox.com/v1/avatar-rules");
        for version in ["v1", "v2"] {
            let address = format!("https://apis.roblox.com/games-autocomplete/{version}/get-suggestion/SEARCH_PREFIX_SECRET");
            http("GET", &address, 200, std::time::Duration::ZERO);
            assert_eq!(endpoint(&address), format!("apis.roblox.com/games-autocomplete/{version}/get-suggestion/<query>"));
        }
        for address in [
            "https://contentdelivery.roblox.com/PRIVATE_SIGNED_LOCATION?signature=SIGNED_QUERY_SECRET",
            "https://t1.rbxcdn.com/PRIVATE_SIGNED_LOCATION?signature=SIGNED_QUERY_SECRET",
        ] {
            http("GET", address, 200, std::time::Duration::ZERO);
            assert!(endpoint(address).ends_with("/<resource>"));
        }
        let file = std::env::temp_dir().join(format!("rsblox-export-test-{}.txt", std::process::id()));
        save(&file).unwrap();
        let log = std::fs::read_to_string(&file).unwrap();
        assert!(log.contains("users.roblox.com/v1/users/<id>"));
        for secret in ["PRIVATE_RESPONSE_SECRET", "COOKIE_SECRET", "QUERY_SECRET", "PRIVATE_MAP_KEY", "PRIVATE_MAP_VALUE", "SEARCH_PREFIX_SECRET", "PRIVATE_SIGNED_LOCATION", "SIGNED_QUERY_SECRET"] { assert!(!log.contains(secret)); }
        std::fs::remove_file(file).unwrap();
    }
}
