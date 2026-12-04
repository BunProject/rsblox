# rsblox

A native **Roblox player client in Rust**, based on [rustudio](https://github.com/rippelz/rustudio)'s egui/eframe architecture. This is a player application, **not Roblox Studio**.

The player shell includes Home, browser-approved account login, real Connections, full-page experience details, and a web-API Avatar editor with a native interactive 3D viewer. It is not a complete replacement client yet.

## Run

Clone with `git clone --recurse-submodules https://github.com/BunProject/rsblox.git`, or run `git submodule update --init --recursive` from the repository root after cloning.
Run the commands below from the **`rustudio/` application directory** (`cd rustudio` from the repository root).
Requires **Rust 1.95+** and a GPU supporting wgpu (Vulkan on Linux, DirectX on Windows, Metal on macOS). The existing `upstream/` source must remain alongside `src/`: its MIT-licensed Tabler font is the bundled icon fallback.
Linux desktop builds also require `pkg-config`, GTK 3 and WebKitGTK 4.1 development packages (`sudo apt-get install pkg-config libgtk-3-dev libwebkit2gtk-4.1-dev` on Ubuntu). The embedded Profile pages use an X11/XWayland window on Linux and Microsoft WebView2 on Windows; see [runtime requirements](docs/BUILDING.md).

```sh
cargo run
```

The Home screen fetches public experience details, vote ratios and thumbnails in the background. It works without a Roblox account. Network errors are visible in the status tooltip and Settings; unavailable counts appear as dashes rather than invented values.

```sh
cargo run -- --offline                  # no network requests
cargo run -- --size 1440x1000
cargo run -- --device-preferences --theme light  # open preferences and select the real theme
cargo build --release
```

On Windows, run `target\release\rsblox.exe`. On Linux/macOS, run `./target/release/rsblox`.

### Local account tool

For explicit account-backed development, create `.env` from [`.env.example`](.env.example) and fill `RSBLOX_ROBLOSECURITY` with your own `.ROBLOSECURITY` cookie value. This is not an Open Cloud API key or CSRF token. The file accepts one literal assignment, optionally quoted; it never executes shell commands or expands variables. `.env` and `.env.*` are Git-ignored, except the empty example.

```sh
cargo run --locked --bin rsblox-account -- check
cargo run --locked --bin rsblox-account -- get https://avatar.roblox.com/v2/avatar/avatar
cargo run --locked --bin rsblox-account -- avatar-preview
cargo run --locked --bin rsblox-account -- photo-avatar
cargo run --locked --bin rsblox-account -- profile
cargo run --locked --bin rsblox-account -- profile-details
cargo run --locked -- --session-env .env
```

The account tool validates the identity first, then prints account/readback JSON without printing the session value. `profile` and `profile-details` query the original essential/supplementary ProfilePlatform partitions; they default to the signed-in user and accept an explicit numeric user ID. Use `--env-file FILE` **before** the tool command for a different file. `avatar-preview` reads the current saved Avatar definition and submits fixed 2D/3D rendering queries, printing their generation state and image URLs without applying anything. Desktop `photo-avatar [EMOTE_ID]` prepares the real native appearance and optionally poses one equipped emote's authored thumbnail keyframe, printing joint/facial-channel counts and a fixed-geometry Closeup camera calculation. It downloads genuine official avatar resources on first use; it is not the photo viewport/editor. Only trusted GET and these fixed read-only Profile, render and asset-delivery queries are exposed: no account mutations, keyring storage or automatic edits are performed by this tool.

The desktop `--session-env FILE` option imports the same validated session in a background worker for normal in-app operations, without restoring another saved account or automatically remembering this one. It does not auto-load `.env`, bypass confirmation/verification, rewrite renewed cookies into the file, or automatically submit changes. Offline mode and `--avatar-user` remain unsigned/read-only and do not read the file. Authenticated success still requires a valid user-provided session; an empty template is rejected before HTTP.

Windows artifacts also include `rsblox-account.exe`, its SHA-256 sidecar and the empty `session.env.example`; from that directory use `.\rsblox-account.exe check` after creating/filling your private `.env`. Actual `.env` files are never packaged.

### Original client fonts and icons

Optional: extract the actual Builder Sans and Builder Icons fonts from the official client ZIP already in this workspace:

```sh
python3 tools/prepare_assets.py ../references/windows/Roblox-Windows-0.748.0.7481526-version-2c6fd5e09aaf4cfa.zip
```

Extracted files live in ignored `.rsblox/fonts/` and load at runtime; they are not embedded in the executable. The font-directory priority is **`RSBLOX_FONT_DIR` → `.rsblox/fonts/` beside the executable → the source checkout's `.rsblox/fonts/`**. An explicit override remains authoritative, including an empty directory for fallback-font checks. Without the files, egui's default text fonts and rustudio's Tabler icons are used.

For a downloaded Windows EXE, prepare the fonts beside that EXE instead of depending on the build machine's source path. The Windows artifact includes `tools/prepare_assets.py`; it needs Python 3.9+ and no additional Python packages. This command fetches only the two checksum-pinned official font packages for the inspected 0.748 deployment (about 9 MB total), not the entire client:

```powershell
python tools/prepare_assets.py --download-reference --output C:\Apps\rsblox\.rsblox\fonts
```

Replace `C:\Apps\rsblox` with the folder containing `rsblox.exe`. Alternatively, pass the local official ZIP and the same `--output` argument. The tool records package/file SHA-256 values in `font-manifest.json`. Keep the six original font files together; they are local optional assets, not part of the published EXE/APK.

## Windows EXE / Android APK

[Build workflow](../.github/workflows/build.yml) produces **Windows x64 EXE** and **Android arm64 APK** artifacts on pushes, pull requests and manual runs. Download them from a completed run's **Artifacts** section. The Android package is debug-signed for sideloading on Android 9+ Vulkan devices and runs in landscape only (either landscape rotation); its Rust code uses the release profile.

See [build instructions](docs/BUILDING.md) for toolchain versions, local builds, signing and installation. Android uses the same native Rust UI through GameActivity, with Android Keystore-backed encrypted saved login.

## What works

- Dark/light/System native player shell with Home, Charts, Avatar and Connections navigation.
- Responsive experience grid and a real account-backed Connections carousel.
- In-app profiles from connection portraits/buttons and the signed-in account name: viewer-specific ProfilePlatform identity/counts and server-ordered supported sections, clickable worn Asset/Bundle cards with in-app descriptions, User creator links, included items and images, featured experiences, and About when provided. View All opens paginated public Creations; game details and Back stay in-client. Public Avatar previews use a separate read-only viewer, never the account's editable draft.
- Item details retain nested Back/Escape navigation and reuse loaded worn metadata; explicit refresh keeps successful details on failure. Asset/Bundle Favorite/Unfavorite uses the authenticated catalog endpoints with loading/error and account-safe results; authenticated end-to-end read/write verification remains pending. Try-on and purchase are not connected. Independent Asset and Bundle192 metadata/420px image contracts pass; full native Bundle navigation and authenticated operations remain unverified.
- Profile's service-provided Connect/accept/ignore/remove and Block/unblock controls use real session-backed mutation paths, with login entry, Block confirmation and account-safe async results. Authenticated end-to-end writes are not yet verified.
- Own Edit Profile includes biography and Display Name read/edit/save with internal Back navigation, debounced name validation and account-safe results. Desktop Username checks live price/free-change/balance and opens the original account-info `?changeusername` route in the private embedded page. Return with Back/Escape to revalidate the same account and refresh names; closing alone is not success. Android Username, original hybrid automatic completion, authenticated write verification, Follow/Unfollow and remaining Profile policy/editor variants are incomplete.
- Service-provided Customize name opens a native private-nickname dialog, separate from Display Name. It reads the target's current alias, supports up to20 Unicode characters and clearing, retains rejected/failed drafts, and refreshes current/cached matching Profiles only after accepted storage. Authenticated alias read/write and full original dialog/policy parity remain unverified.
- Desktop Profile Report opens the original Roblox report page inside a separate private system WebView, with Back/Escape, loading/error/retry and account-change cleanup. It requires login and a system WebView runtime; Android Report and the revamp overlay are not connected. Device verification is deferred to the user's devices.
- Global experience search with real legacy autocomplete, arrow/pointer selection, Enter confirmation and clear/Cancel; local feed filters remain available offline.
- Public experience metadata, ratings, and thumbnails from Roblox APIs.
- Full-window experience pages with a large screenshot gallery, creator/metadata, About, game-pass Store, paginated Servers, favorites and working browser links.
- Real Connections, incoming requests, people search, presence/headshots, request/accept/ignore/remove actions and pagination.
- More → Settings: source-reconstructed desktop list with policy-selected Spending/Billing labels and a real persisted **Device Preferences → Reduce motion** control plus per-account **System / Dark / Light** color-mode selection. Account/security/payment destinations and other preferences are still incomplete.
- The gear opens app tools with account management, refresh, Connections visibility and **Export log**: native desktop Save As or Android share/export chooser; bounded protocol/schema diagnostics without session credentials or response bodies. Explicit offline mode is also available.
- **Ctrl+K** to focus search; **Escape** to cancel a search draft / dismiss a dialog.
- PNG screenshot capture for checking the actual native window.
- Roblox browser-code sign-in using rustudio's QuickLogin, account identity, system-keyring persistence, and local logout.
- Avatar wardrobe/inventory, equipped items, R6/R15, body scale/skin tone, accessory adjustments, layered-clothing metadata, and saved-character management.
- Native Profile **Edit Emotes** → eight emote slots, owned inventory, local assignment/removal, separate Save/Discard and verified-readback acceptance, without discarding body/clothing drafts.
- Native textured/depth-tested 3D saved-avatar and unsaved-draft rendering with drag-to-orbit, scroll/pinch zoom, Reset view and real service-rendered 2D previews.
- Desktop Profile **Edit Profile Picture** → genuine native posed avatar, owned-emote thumbnails, circular Closeup camera, independent photo draft, Reload, Reset camera and guarded Back/discard. Saving requires an accepted response and matching fresh readback; live photo-save acceptance remains unverified.

Home no longer has a fixed game list or fabricated Continue history. Signed-in Home requests Roblox's Omni discovery feed, preserving returned collection titles, experience order and page tokens. Continue appears only when Roblox returns it. Signed-out Home browses public Charts collections, without pretending they are personal history/recommendations. Charts uses the actual Charts service, not a local player-count sort. See All stays within its selected collection. Online search uses Roblox's blended search service and renders its Game groups in server order; typing retrieves real legacy suggestions without replacing the last confirmed results. Offline search filters the loaded feed. User/Text groups, SDUI autocomplete/results, history and search pagination are not implemented. API failures remain visible instead of falling back to a curated selection.

**Not connected yet:** party/chat, notifications, account balances, and game launching. Play and Join stay disabled. The general Avatar viewer uses Roblox's saved-state or draft-render OBJ/MTL export; the desktop Profile photo editor instead uses the real native rig/material/skin pipeline. The original staged photo flow, frame/background editing and live photo-save acceptance remain incomplete. Native emote-slot assignment is connected, but its animated preview and actual user-authorized save verification remain pending. Original-client pixel parity remains unverified.

See the [Windows UI parity audit](docs/UI-PARITY.md) for the all-page/state inventory, concrete implementation differences and evidence still required before claiming original-client parity.
The active implementation order and checklists are maintained in [PLAN.md](docs/PLAN.md): Profile, experience details, Connections, then Avatar; miscellaneous UI follows these core destinations.

The upstream `upstream/` source remains unchanged. rsblox links its account flow/types and native avatar preparation, rig and rendering pipeline; it does not yet integrate live game joining or runtime sessions.

## Log in and edit your avatar

1. Click **Log In → Sign in with your browser**. Copy the displayed code and open the official Roblox confirmation page. Approve the login using your own Roblox account; rsblox does not ask for your password.
2. **Remember me** saves the session in the operating system's credential service, under the separate `rsblox` service. If a Linux Secret Service/keyring is unavailable, login still works for the current session; open the account dialog to see storage errors.
3. Open **Avatar**. Browse **Currently Wearing**, **Clothing**, **Accessories**, **Head & Body**, or **Animations**. Inventory pages have search and **Load more items**.
4. Select items or change skin/scale settings, then click **Apply changes**. **Discard changes** restores the loaded avatar. Local draft changes generate real 2D/3D previews after a short debounce, without applying them. Loading/errors do not substitute the saved model for a draft; Discard returns to the saved image/model. Previewing does not change the account.
5. Right-click an equipped item → **Adjust item** for supported accessory position/rotation/scale, layered-clothing order/puffiness, or dynamic-head face animation. These are also draft changes.
6. **Characters** supports wear/create/rename/replace/delete. Replacement and deletion require confirmation. Saving a character does not silently discard your current draft.
7. **3D** is the default preview: drag to rotate, scroll/pinch to zoom, double-click or use **Reset view**. Roblox currently requires login for 3D exports; explicit public previews can use **2D** without logging in. **Refresh** retries model/image generation.

Open **Connections** or Home's **See All** to manage your account's connections. Click an experience thumbnail to open its full content page; **Back** or **Escape** returns to the previous page. [Social and experience notes](docs/SOCIAL-EXPERIENCES.md) document the API behavior and verification boundaries.

The account menu's **Log Out** clears this app's in-memory session and saved keyring entry; it does not call Roblox's server-wide session logout or sign out your browser. **Advanced** offers masked import of your own existing `.ROBLOSECURITY` session. Never put cookies in source files, screenshots, issue reports, or CLI arguments.

```sh
cargo run -- --avatar                 # open the editor
cargo run -- --login                  # open the account dialog
cargo run -- --avatar-user 1          # read-only public preview; does not restore a saved login
cargo run -- --experience 1686885941   # open a full experience page
cargo run -- --profile 1              # open a public profile inside the client
cargo run -- --profile 1 --profile-list followers  # open the actual permission-aware list
```

See [authentication and avatar notes](docs/AUTH-AVATAR.md) for API contracts and verification limits.

## Verify

```sh
cargo test
cargo clippy --all-targets -- -D warnings
cargo run -- --screenshot shots/home.png
cargo run -- --offline --size 800x900 --screenshot shots/home-small.png
cargo run -- --avatar-user 1 --screenshot shots/avatar.png
cargo run -- --experience 1686885941 --screenshot shots/experience.png
cargo run -- --avatar --offline --screenshot shots/avatar-3d.png
cargo test --locked live_discovery_contract -- --ignored  # public Charts pagination
# Optional native Vulkan GPU readback test (not an emulator):
cargo test native_gpu_ -- --ignored
# Optional real-network tests (the login test creates a challenge, but cannot approve it):
cargo test live_public_avatar_contract -- --ignored
cargo test live_browser_login_challenge -- --ignored
cargo test live_experience_contracts -- --ignored
```

In a Linux Codespace without a desktop:

```sh
sudo apt-get update
sudo apt-get install -y xvfb libxkbcommon0 libxkbcommon-x11-0 libegl1 libvulkan1 mesa-vulkan-drivers
xvfb-run -a -s '-screen 0 1600x1200x24' cargo run -- --screenshot shots/home.png
```

Screenshot mode waits for background public/account/avatar data and images to finish loading (up to 25 seconds), writes the PNG, then exits. Offline captures are deterministic and need no Roblox service access.

## Structure

| Path | Purpose |
| --- | --- |
| `src/main.rs` | Native window and CLI |
| `src/android.rs` | Android GameActivity entry point and encrypted credential-store setup |
| `android/` | Android application, manifest, Java launcher and Gradle packaging |
| `../.github/workflows/build.yml` | Windows EXE and Android APK artifact builds |
| `tools/build_android.sh` | Native Android build, lint, signature verification and checksum |
| `src/lib.rs` | Player shell, Home, search, Charts, full-page navigation, screenshot capture |
| `src/search.rs` | Original legacy autocomplete service, search field, suggestion selection and isolated request state |
| `src/account.rs` | Browser login, isolated keyring, authenticated transport and account dialog |
| `src/connections_api.rs`, `src/connections.rs` | Real friends, requests, search, presence and account-isolated social UI |
| `src/experience.rs` | Full-page experience media, metadata, Store, Servers and favorites |
| `src/assets.rs` | Shared bounded anonymous HTTPS CDN/image loading |
| `src/avatar_api.rs` | Avatar/rules/inventory/outfit API models, draft operations and thumbnails |
| `src/avatar_ui.rs` | Responsive wardrobe, body controls, item adjustments and character dialogs |
| `src/avatar_model.rs` | Authenticated 3D export loading, OBJ/MTL parsing and normalized scene data |
| `src/avatar3d.rs`, `src/avatar3d_gpu.rs`, `src/avatar3d.wgsl` | Isolated model state, interaction, native textured wgpu renderer and lighting |
| `src/avatar_ui_tests.rs` | Headless editor rendering and account-data isolation regressions |
| `src/catalog.rs` | Public experience selection and background API/image loading |
| `src/style.rs` | Client theme, runtime fonts, icon rendering |
| `tools/prepare_assets.py` | Extract optional fonts from an official local ZIP |
| `tools/inspect_client.py` | Read-only module / bytecode-string / EXE-offset inspection |
| `docs/CLIENT-REFERENCE.md` | Verified Windows-client evidence and estimated UI decisions |
| `upstream/` | Existing upstream editor/engine/player source, left unchanged |

See [client reference notes](docs/CLIENT-REFERENCE.md) for the inspected modules, executable offsets, and the limits of the current visual reconstruction. Pixel-perfect parity has not been established against an official running-client screenshot.

## Credits

App Information (More → About → App Information) shows this build's actual rsblox version and the bundled rsblox/rustudio/Tabler notices in the source-reconstructed native version/license layout. It does not display a fabricated Roblox engine build, channel or CoreScript version. The displayed notices are not yet a complete inventory of transitive Rust/Android dependencies.
- rsblox source: MIT; see [LICENSE](LICENSE).
- rustudio contributors: existing Rust architecture and Tabler assets; see [upstream/LICENSE-MIT](upstream/LICENSE-MIT).
- Tabler Icons © Paweł Kuna: MIT; see [upstream/assets/tabler/LICENSE](upstream/assets/tabler/LICENSE).
- Roblox Builder fonts/icons and experience images remain their respective owners' content. Fonts are extracted locally, images are requested at runtime; neither is committed as rsblox source.

Independent project. Not made, endorsed, or supported by Roblox Corporation.
