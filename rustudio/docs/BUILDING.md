# Windows and Android builds

## GitHub Actions

All local commands below run from **`rustudio/`** (`cd rustudio` from the repository root). The GitHub workflow remains at repository-root `.github/workflows/build.yml` and sets that working directory for its commands.
`.github/workflows/build.yml` runs on pushes, pull requests and manual **Run workflow** requests. The jobs build independently and upload these artifacts for 14 days:

| Artifact | Contents |
| --- | --- |
| `rsblox-windows-x64` | `rsblox.exe`, SHA-256 checksum, README, license notices and `tools/prepare_assets.py` for optional local fonts |
| `rsblox-windows-ui` | Native Windows Home desktop/narrow and signed-out Avatar PNGs, process logs and capture checksums |
| `rsblox-android-arm64` | `rsblox-android-arm64.apk`, SHA-256 checksum, README and license notices |

Download them from **Actions → Build Windows EXE and Android APK → a completed run → Artifacts**. No repository secrets are needed. The Android APK is debug-signed for sideloading, not a Play Store release. Its Rust code uses the release profile. A fresh CI runner generates a different debug signing key; Android cannot update an existing installation signed by another key. Uninstalling it removes its local data and saved login.

Both jobs use `Cargo.lock`. Windows runs the default tests and Clippy before compiling, then launches the actual release EXE for three native GPU screenshots with forced fallback fonts, then the same three captures with original Builder fonts beside a relocated EXE and an unrelated empty working directory using `tools/check_windows_ui.ps1`. Each capture must exit successfully and write a PNG at the requested pixel dimensions (the CI runner uses 100% scaling); timeouts, nonzero exits, wrong dimensions or missing/invalid images fail the job. Screenshot mode disables eframe's initial monitor-size clamp so a 1024×768 runner monitor cannot silently turn a requested 1440×1000 capture into a smaller viewport. UI evidence is uploaded even if a capture fails, so available logs can be inspected. These checks cover native startup/rendering for the captured routes, not original-client pixel parity, authenticated states or every interaction. Android runs target-specific Clippy, compiles the Rust shared library, assembles the actual application with Gradle, runs Android Lint, verifies its APK signature and 16 KB ZIP alignment, and computes a checksum. A failed build, lint or signature check prevents artifact upload.

The app in `rustudio/` depends on the unchanged `upstream/` Git submodule for `rustudio-account`, native-photo `rustudio-core` / `rustudio-engine`, the matching vendored egui/runtime crates and the MIT Tabler font. Clone with `--recurse-submodules`, or run `git submodule update --init --recursive` from the repository root. The submodule is pinned to **`93fecde4f9de04f1aaf16ea1a50c43e6813c8285`**. The Windows UI check also downloads two SHA-256-pinned official font packages into a temporary relocated application folder. The original fonts are never embedded or included in the EXE/APK or uploaded artifacts; only the rendered screenshots and font checksums are uploaded.

## Windows locally

Install Rust 1.95+ and Visual Studio Build Tools with the **Desktop development with C++** workload and Windows SDK, then run in a PowerShell developer terminal:

Default tests also require a **JDK 17+** (`JAVA_HOME` set to its installation): the JNI error-handling regression starts a real local JVM. Java is a test/build dependency, not a desktop application runtime requirement.

```powershell
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
cargo build --locked --release --target x86_64-pc-windows-msvc --bin rsblox
.\target\x86_64-pc-windows-msvc\release\rsblox.exe
```

The executable uses the bundled MIT font fallback when no optional Roblox fonts are installed. It does not require a separate Rust runtime or a `rsblox.dll` file. If the MSVC runtime is not already installed, install Microsoft's current Visual C++ x64 Redistributable.

Profile's embedded Report and Username pages additionally require the current Microsoft Edge WebView2 runtime. Missing or older runtimes produce an in-app error; rsblox does not fall back to a persistent browser context or an external browser. The Windows package includes `WEBVIEW-LICENSES.txt`; it does not bundle the WebView2 runtime.

To use the original fonts with a relocated Windows build, run `python tools/prepare_assets.py --download-reference --output C:\Apps\rsblox\.rsblox\fonts` after putting `rsblox.exe` in `C:\Apps\rsblox`. `RSBLOX_FONT_DIR` overrides the executable-relative folder; development builds otherwise retain the source-checkout fallback. For native capture checks, run `./tools/check_windows_ui.ps1` and `./tools/check_windows_ui.ps1 -ReferenceFonts` in PowerShell 7. The latter downloads only the two pinned font packages, launches a copy of the EXE outside the checkout without a font environment override, and writes evidence beneath `target/windows-ui/reference-fonts/`.

## Linux desktop requirements

Install `pkg-config libgtk-3-dev libwebkit2gtk-4.1-dev libasound2-dev` before compiling on Ubuntu. The shell remains native egui/wgpu; Profile Report and Username host private WebKitGTK views. Child embedding currently requires an X11/XWayland window. A native Wayland handle returns a visible error rather than opening the account's page in an unrelated browser. No WebView testing is added to the device workflow; the user will verify these operations on their own devices.

Desktop native-photo preparation adds the upstream engine's ALSA build dependency. For Linux→Windows `cargo xwin` checks, put **Clang19+** `clang-cl` first on PATH; the current MSVC STL rejects Clang18. Native Windows builds use the installed Visual Studio C++ toolchain. Do not bypass the compiler-version assertion.

## Android locally

Supported package: **arm64-v8a**, Android **9/API 28+**, Vulkan-capable GPU. It runs the same Rust/egui client through **GameActivity**, including the on-screen keyboard, browser-code login and Avatar UI; it is not a WebView or an APK containing an unlaunchable desktop executable.

The Android activity is **landscape-only** (`android:screenOrientation="sensorLandscape"`): either left/right landscape rotation is allowed, portrait is not requested. There is no separate portrait/mobile UI target.

Install JDK 17 (JDK 21 also works), Gradle **8.13**, Android command-line tools, Rust, and these SDK components:

```sh
sdkmanager 'platforms;android-35' 'build-tools;35.0.0' 'platform-tools' 'ndk;28.2.13676358'
rustup target add aarch64-linux-android
cargo install cargo-ndk --version 4.1.2 --locked
export ANDROID_HOME=/path/to/android-sdk
bash tools/build_android.sh
adb install -r dist/rsblox-android-arm64.apk
```

The script accepts `ANDROID_NDK_HOME` for a nondefault NDK location and `GRADLE_BIN` for a nondefault Gradle executable. With `ANDROID_HOME` unset, it uses `ANDROID_SDK_ROOT`. Generated libraries, Gradle caches/build outputs, APKs and private keystores are ignored by Git. `dist/rsblox-android-arm64.apk.sha256` contains the APK's checksum.

`src/android.rs` initializes the renderer and Android credential store. `android/app/` supplies the manifest, launcher activity, theme and GameActivity Java dependency. Gradle's prefab support is deliberately not enabled: `android-activity` builds the matching native GameActivity glue itself. The NDK 28 toolchain emits 16 KB-compatible native libraries.

On Android, remembered sessions use **Android Keystore-backed encrypted storage** in the app's private data, not the desktop-only `keyring::Entry` adapter. Backup is disabled so encrypted session data cannot be restored without its device key. Missing credential storage still allows a temporary login. The package requests Internet access only; no browser-cookie, file-storage or account permissions are requested.

This build infrastructure does not add online game joining or other features missing from the desktop client; the native 3D saved-avatar viewer is shared across platforms. Desktop CLI screenshot flags are not Android launch options. An APK build/signature check alone is not a device-launch or authenticated-login test.
