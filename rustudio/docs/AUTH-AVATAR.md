# Authentication and Avatar editor

## Account flow

`src/account.rs` reuses `rustudio_account::quick_login::QuickLogin` and its `Profile` type. This is Roblox's browser-approved cross-device login, **not OAuth**. The app creates a code, opens the official confirmation URL, polls for approval, then validates the returned session with `GET https://users.roblox.com/v1/users/authenticated`.

The user must approve the code in their own Roblox browser. No password or browser-cookie scraping is involved. Advanced session import accepts only the value of the user's own `.ROBLOSECURITY` cookie and masks it in the UI.

Saved credentials use the system keyring service **`rsblox`**, account **`roblox-session`**, separate from rustudio's credentials. There is no automatic project-file credential cache or plaintext fallback; the explicit, user-managed development env file below is opt-in. Linux needs a running Secret Service/keyring to remember a session; temporary sign-in still works without it. Android uses its Keystore-backed encrypted credential store through `keyring-core`; see [build notes](BUILDING.md).

The authenticated transport:

- Sends credentials only to Roblox HTTPS hosts on port 443, without redirects.
- Handles CSRF challenges for POST, PATCH and DELETE and replacement session cookies.
- Does not include cookie/token values or arbitrary server response bodies in errors or Debug output.
- Uses zeroizing buffers for held session values and clears the advanced input when the dialog closes.
- Rejects requests after local logout; stale worker events cannot replace the current account/editor state.

Desktop Profile Report and Username use separate private embedded contexts, not an existing browser profile. Credentials are transferred only after the private context is established. On return from Username, the app reads that context's cookie for the trusted Roblox site and validates the account ID before adopting a renewed session; it rejects a different account and never treats closing the page as a completed change. Shared name metadata updates do not replace the session or Avatar drafts. Original hybrid automatic completion and authenticated/device verification remain pending; return with native Back/Escape. Password entry, if requested, belongs to Roblox's page, not a native rsblox input.
Private Profile nicknames use the service-provided EditAlias action, a session-scoped names query and `contacts.roblox.com/v1/user/tag`. They are separate from public Display Name/Username edits and never replace the account session or shared account names. Only an explicit Success status is accepted; Moderated/unknown statuses and transport failures retain the input, with account/editor isolation for late results. Real authenticated nickname reads/writes and permissions remain unverified.

**Log Out** is local to this app: it disables its session and removes the keyring entry, not Roblox's server-side session. It does not log out a separate browser. An already transmitted request cannot be withdrawn by closing a dialog or logging out.

## Explicit local session file

The source tree includes `.env.example`; the user may create ignored `.env` with one literal `RSBLOX_ROBLOSECURITY="..."` assignment. The reader supports UTF-8/BOM, LF/CRLF, comments, optional `export` and matching single/double quotes. It does not source the file, interpolate values, merge process environment variables, echo invalid entries, or include file contents in errors. File bytes and held session values use zeroizing buffers.

`cargo run --locked --bin rsblox-account -- check` validates and prints only ID/Username/Display Name. `get HTTPS_URL` uses the shared authenticated GET transport; `profile [USER_ID]` / `profile-details [USER_ID]` query essential/supplementary ProfilePlatform data. `avatar-preview` reads the current saved definition and submits fixed2D/3D render requests without applying changes. The tool exposes no generic POST/PATCH/DELETE or account mutations, never remembers the session in the keyring and does not print the cookie. Returned account JSON is intended for local inspection, not public evidence dumps.

`cargo run --locked -- --session-env .env` explicitly imports the file through the existing generation-safe account event path, without keyring restore/save. It retains normal account isolation, redacted diagnostics, trusted HTTPS/443 origins, CSRF/challenge handling and credential rotation. Close/cancel/logout reject late import events. The app does not write or renew the env file; replace an expired value manually. `--offline` and the unsigned `--avatar-user` preview skip this import. Default launches continue to use the existing saved-login/browser-approved flow, not implicit dotenv loading.

File/parser/error-redaction and stale-import tests do not establish a successful real-account login or write. After the user supplied their session, identity validation and both ProfilePlatform partitions succeeded live. Native authenticated navigation and account writes remain pending; no WebView/device test is added by this tooling.

## Editor behavior

The Avatar page has a responsive preview/wardrobe layout, with stacked panels on narrow windows. It loads the signed-in avatar, account-aware rules, owned inventory and saved characters in background workers. UI interactions never block on HTTP.

- **Currently Wearing:** inspect and remove equipped items.
- **Clothing:** layered tops/bottoms/outerwear/shoes and classic shirts/pants/T-shirts.
- **Accessories:** hats, hair, face/neck/shoulder/front/back/waist accessories, eyebrows, eyelashes, makeup and gear.
- **Head & Body:** R6/R15, server-bounded height/width/head/body-type/proportion sliders, full body-color palette and custom RGB picker with all-body/per-region selection, and individual body parts/heads/faces.
- **Animations:** equipped/owned movement animations and moods.
- **Emotes:** Profile's service-provided Edit Emotes action opens a native eight-slot editor. Select a slot, assign an owned inventory item or remove it, then use separate **Save emotes** / **Discard emote changes**. Clothing/body drafts remain separate; closing and reopening from Profile retains both drafts. Reload keeps known slots/items and pending edits in place.
- **Adjust item:** supported accessory position/rotation/scale using the server's refinement bounds; layered-clothing order/puffiness; dynamic-head facial-animation toggle. Existing metadata is retained when wearing or saving assets.
- **Characters:** search, wear, create from the draft, rename, replace and delete, with confirmation dialogs for replacement/deletion.

Body/clothing edits remain local until **Apply changes**; emote slots remain local until **Save emotes**. **Discard changes** restores the loaded state. Wear limits and exclusive slots come from Roblox's rules. New layered clothing gets required ordering metadata. Saving/renaming/deleting a character or redrawing the thumbnail does not silently discard an existing draft.

Applying a draft uses several API mutations, not an atomic transaction. If one fails, earlier mutations may already have succeeded. The app reloads the actual avatar and keeps the draft so the user can inspect/retry remaining differences. If verification itself fails, further writes are disabled until Reload succeeds. The error is displayed, not silently treated as a successful save.

### Preview and parity limits

The default preview is a **native interactive 3D mesh**, not a rotating flat thumbnail. It requests Roblox's `avatar-3d` export using the signed-in session, downloads OBJ/MTL/textures anonymously from Roblox's HTTPS CDN, normalizes the bounds, and renders textured triangles with a depth buffer, lighting, alpha and supported MSAA through wgpu. Drag or touch-drag orbits the camera; scroll/pinch zooms; double-click / **Reset view** restores the view. **2D** retains the real Roblox-generated thumbnail option.

When an authenticated own draft differs from the loaded Avatar, both previews use real POST `https://avatar.roblox.com/v1/avatar/render` results for that draft, not the saved avatar. Requests retain asset/refinement/layer metadata, RGB body colors, scales and rig, and debounce350ms. A draft change clears the previous model/image before replacement; a failed request shows its error rather than substituting the saved appearance. Discard returns to the saved model/thumbnail; Apply / Redraw also invalidates the model. Generation can be delayed, with bounded Pending polling and explicit **Refresh**; HTTP429 is not automatically retried. Export loading is asynchronous, account-isolated, memory-bounded and not persisted to disk. Signing out clears the old CPU model, GPU buffers and pending-result generation. A neutral mannequin is shown only when no user is selected; it never substitutes for a failed or loading account model.

Export OBJ/MTL/texture references resolve bare CDN identifiers on their own XOR shards and explicit paths/URLs relative to the returned descriptor; the loader no longer assumes every reference is a 32/64-character hexadecimal hash. Opaque/prefixed paths and full CDN URLs are accepted, and texture URL queries/fragments are excluded from material filename matching. The shared download boundary still enforces anonymous HTTPS/443 Roblox CDN only. Settings log export records the failing endpoint, safe schema path, generation state and parse failures without payloads or credentials. Authenticated export download compatibility is not established by the parser/GPU tests alone.

The current 3D endpoint rejects anonymous requests. `--avatar-user` intentionally skips saved-login restore, so use its **2D** option for anonymous public inspection. This is a static server-exported mesh with interactive viewing, not a local skeletal rig, animation runtime or draft clothing-deformation solver. Failed/missing item images can also be retried explicitly.

Emote configuration uses explicit authenticated GET `/v4/avatar?selectionTypes=3`, preserving actual slot IDs/names rather than treating emotes as wearable assets. A user-driven PATCH `/v4/avatar` sends only `UpdateEmotes` and the complete `emoteRequestModels` array. Success requires `success:true`, no reported invalid emotes and actual matching slot/asset readback. Failures retain the draft; failed verification disables further saving until Reload succeeds. Original Profile routing is backed by bundled21#46342 and deferred22#5128; the v4 wire model is additionally cross-checked against public schema/source references, not inferred from the old wearable limit. No live account save has been performed. The general Avatar viewer does not preview the selected emote's pose.

Local 3D emote/animation playback, marketplace purchases and accessory-adjustment gizmos are not implemented. These are not represented by fake working controls. Original-client pixel parity has not been established against a running official client screenshot. The editor is not claimed to be the complete official Avatar experience.

`--avatar-user USER_ID` is an explicit, read-only **public avatar preview** for inspection/screenshots. It skips automatic saved-login restoration, does not use sample inventory as a real account, and cannot change that user's avatar.

### Profile-photo protocol and native-rig investigation

These are read-only research results, **not a shipped photo editor**. The current delivery remains source `422aa73` / CI `46905628312`.

- Real `/v1/avatar/render` requests compared the same saved definition with three candidate placements: `avatarDefinition.thumbnailCustomizations`, `thumbnailConfig.thumbnailCustomization`, and `thumbnailConfig.camera` / `emoteAssetId`. With Hello and changed camera values, all four Completed 420×420 images were pixel-identical (SHA256 `24248c1391b52a456edc47e4c6f1cdf4ddaea41286f5b5790401379787e7c86a`). These placements do not establish functional photo/emote preview; this is not an endpoint-absence claim. The saved avatar definition was unchanged.
- Fixed, authenticated read-only asset delivery resolved all 14 actual worn models. Observed locations used exact host `contentdelivery.roblox.com`, not only `*.rbxcdn.com`; these responses used HTTP gzip encoding. The private downloader enforced HTTPS443, no user info or redirects, and separate 16 MiB compressed/decoded limits without forwarding the session to the content host. This does not broaden the application's existing CDN allowlist.
- Default delivery of the actual DynamicHead was a legacy SpecialMesh, **not** its R15 head. A fixed read-only POST `/v1/assets/batch` with `assetFormat:"avatar_meshpart_head"` supplied the actual MeshPart and FaceControls. A temporary ignored network probe checked the unchanged avatar before/after, then was removed from production source. The legacy package is not silently counted as a correct R15 head.
- An isolated project reused the unchanged pinned upstream `Document::decode`, `avatar::dress`, native animation runtime and `Rig::{read,solve}` / `write_pose`. The pinned Windows client's authored R15 skeleton was decoded directly; no procedural fallback was accepted. The Studio-only `insert_character` locator rejected the Player archive's layout, so no empty Studio directory or fabricated installation marker was used to bypass that rejection.
- On the real 14-asset appearance, all 15 resulting body/head mesh references were checked against the actual source packages, including the formatted dynamic head. The actual Hello animation (`3576686446` → `10714359093`) produced four pairwise-distinct solved poses at 0/0.5/1/1.5s, with 15 native Motor6Ds, five carried accessories and 21 solved parts per sample. This establishes local decoding/assembly/pose sampling, **not** textured/facial/skinned viewport rendering, camera controls, save acceptance, Windows/device or original-runtime parity.

Ignored evidence is under `.rsblox/ui-checks/profile-preview/`: `photo-render-probe/verification.json`, `photo-head-probe.log`, `photo-own-rig-runtime-probe.log`, `photo-own-rig-provenance.sha256`, and `photo-rig-probe/{native-own-verification,native-own-animation-samples}.json`. The earlier pose-only research executable SHA256 is `80ac61d9e630623fa6146749e6d75652dc2eca133d2a771c8c6934c3cd6ea380`; the actual appearance/asset responses and proprietary reference models remain private and uncommitted. No account configuration was saved; no WebView operation or device test was performed.

### Actual native textured and facial rendering (isolated, not shipped)

The subsequent isolated probe now also reuses the unchanged upstream `Game::sync_draws`, `Renderer::render/read_frame`, texture/clothing compositing and native skin/FACS path. It downloaded the 58 actual referenced resources (3,485,148 bytes) without forwarding credentials to delivery locations. Four 512×512 Vulkan/llvmpipe frames at the real Hello times 0/0.5/1/1.5s each had 20 loaded textured meshes, 14 clothing composites and no pending resources. Pixel checks found 32,318–33,101 colors and 104,371–110,736 non-background pixels per frame; every pair differed by 114,618–142,795 pixels. A successful render call or solved pose alone was not counted as visible rendering.

The compositor's Studio-only resource lookup initially left 14 resources pending. Genuine `content-avatar.zip` and `extracontent-scripts.zip` were fetched from official Studio `version-7f4fdf0456f844a4`; Windows ZIP separators were normalized and 255 actual files extracted. The authored R15 template and all three R15 compositor meshes were byte-identical to the pinned Player reference. No empty scripts directory or fabricated installation marker was used. The pinned Player's actual `content/textures3/studs.dds` was supplied at the renderer's expected legacy-surface path, eliminating its missing-resource warning without changing the four avatar frame hashes. These are private resource subsets, not a claim that Studio or the original Player was run.

The actual dynamic head has a 65-bone skinned/FACS mesh. A separate local `JawDrop=0.8` diagnostic changed 3,006 of its 5,424 triangle corners. With other body/accessory parts explicitly hidden locally and the head framed closer, it changed 7,555 pixels; resetting restored both exact geometry and the entire image. With the full actual appearance retained, only 12 pixels changed, so that small delta alone was not treated as facial proof. This diagnostic establishes genuine own-head deformation, **not** correct emote facial animation, all controls, proportions or original photo-camera behavior.

The complete saved Avatar was read back unchanged after these operations. No account save, QR creation, WebView operation or device test was performed. At that isolated-render milestone, product sources, manifests and lockfile were unchanged; delivered source/dist remained `422aa73`. Closeup/FullBody UI, actual photo camera/clamps/frames, draft/Back/account isolation and accepted-only photo saving remain unfinished.

Private evidence: `photo-native-render.log`, `photo-native-render-verification.log`, `photo-native-render-provenance.sha256`, and `photo-rig-probe/{native-own-render-verification,native-head-deformation-verification,studio-resource-provenance}.json`. Research executable SHA256: `57f5ec0055576627c547491b2997bfed681bd50dcf8f1a17a8fe3b8a6d324ff1`; render-verification SHA256: `debca7f7e60cfe6b76cb92cb2b66f9f2f82940917842b9638ba33e0dff742fab`. Account JSON, signed delivery URLs, models and images remain private/uncommitted.

### Production native-appearance preparation (photo UI still pending)

`src/avatar_photo_assets.rs` now integrates the actual appearance/resource path into the desktop product, reused by the fixed read-only `rsblox-account photo-avatar [EMOTE_ID]` command. It reads the current saved avatar, explicitly requests R15 MeshPart heads, removes executable scripts from imported models, preserves resource versions, uses upstream `avatar::dress` and resolves the actual mesh/texture/clothing references into the native cache. It does not expose arbitrary POST or copy private reference models into the package. Delivery locations use a separate anonymous pooled agent with HTTPS443, no user info or redirects, and only `*.rbxcdn.com` / exact `contentdelivery.roblox.com`; the existing general image/CDN loader is unchanged.

When genuine Studio avatar resources are absent, the loader downloads the official avatar package plus actual PlayerScripts subset into an automatically cleaned staging directory and renames only a validated installation into place. Windows ZIP separators are normalized; absolute/traversing/alternate-stream paths and oversized files/packages are rejected. The loader creates neither empty substitute scripts directories nor fabricated installation markers. Each delivered resource has a 16 MiB decoded limit and each batch/resource set a 96 MiB payload budget. New direct regressions exercise real ZIP extraction/path refusal and imported-script removal without mocked network responses.

Delivery-path redaction was also extended to exact contentdelivery and CDN hosts: a regression first reproduced a signed resource-path leak in exported diagnostics, then passed after masking the entire resource path. Response bodies, signatures and session values remain excluded.

The production binary was exercised with a fresh isolated HOME, no resource override and an explicitly absent API dump: it installed 255 genuine files, prepared the actual 219-instance appearance / 15 native joints and read the equipped animation's 1,188 instances, exited0 and left no staging directory. Complete saved Avatar readback and the session env file remained unchanged. Two earlier transport failures remain recorded; the later final fresh installation passed in 4.89s with the pooled downloader. Both-font suites pass147/0/15 intentionally ignored; Linux and Windows all-target Clippy, Android arm64 API28 Clippy, both Linux binaries and19 parser tests pass. Both Windows x64 binaries also cross-linked successfully; this is not native Windows execution. Linux→Windows C++ checking requires Clang19+ for the current MSVC STL; it passed with genuine Clang19.1.1, without changing upstream or suppressing the compiler check.

This is **production asset preparation**, not product pose/render/camera/save verification. The prior textured/FACS images remain isolated-research evidence. Closeup/FullBody UI, original camera/clamps/frames, actual emote preview, drafts/Back/account isolation and accepted-only photo saving remain unfinished; no new photo control is represented as usable. The follow-up independent CI47114532771 audit has replaced `dist/` with source7b661b5 binaries; those bytes still contain preparation only, not the newer pose/camera layer. Private evidence is `photo-loader-current-{live,readback,verification}.json` and `photo-loader-{tests,fallback,clippy,windows-llvm19,android,build,parser}.log` under the ignored Profile preview directory.

### Original thumbnail poses and Closeup camera calculation (not the photo page)

`avatar_photo_assets::Animation` now selects the original `ThumbnailKeyframe` **as a one-based keyframe index**, preserving the clip's authored child order. Missing, nonpositive or out-of-range indices use frame`ceil(frame_count/2)`. It does not infer a time from30fps or sort the frames. This follows pinned Windows `Thumbnailing/EmoteUtility` module3545#13/#61. The actual Hello wrapper selects frame27 at **1.094s**, not0.9s. The original Profile Closeup flow #46491 applies that static pose; the earlier four animated research samples are not its chosen thumbnail pose.

`avatar_photo_scene.rs` uses the genuine prepared rig and upstream `Rig::solve` / `write_pose` for the selected Motor6D transforms, resets previous joint/bone/facial transforms, and applies the selected NumberPose facial channels. A regression reproduced dropped facial channels when a valid FaceControls property had no explicitly stored default; property resolution now uses the existing class schema instead. The regression failed before that fix and passes afterward.

Closeup framing follows bundled21#46493/#46495/#46497 and Thumbnailing modules3541/3542/3543: flatten the actual Head orientation (use UpVector for a near-vertical face), include only head-attached accessories, clip hanging accessory bounds at the head's lower plane, use head margin1.1, compute the actual circular cutout FOV and focus offset within the70-degree viewport, and clamp distance0.5–2.5 and yaw±60degrees. Focus and camera matrices come from the posed native document, not saved-export bounds or an arbitrary orbit distance. Tests check indexed selection/fallbacks, solved geometry, facial reset, excluded body accessories, clipped hair, off-center projection and clamps.

The calculation-layer read-only production binary prepared the actual219-instance appearance, selected Hello frame27, applied15 joint transforms /21 solved parts /2 facial channels, and produced finite Closeup camera geometry for the explicitly reported600px viewport /60px top /300px diameter. It also prepared the neutral21-part pose. Complete saved Avatar and the mode600 session file remained unchanged. This is **native pose and camera calculation**, not a rendered/interactive photo viewport, FullBody framing, photo drafts/navigation, frames or accepted saving. Both font-mode suites pass150 tests with15 intentionally ignored; Linux/Windows all-target Clippy, both Linux and Windows binaries, Android arm64/API28 Clippy and19 parser tests pass. Private evidence is `photo-scene-{verification,current,neutral,after}.json`, `photo-scene-facial-before.log` and the corresponding tests/platform logs.

### Desktop product photo editor and verification boundary

`avatar_photo.rs` now reuses the actual native `Game` scene/material/clothing/skin renderer for a Profile photo page, rather than cropping the static exported Avatar. It reads real thumbnail settings and owned emote inventory, normalizes optional settings at ingress, keeps photo drafts independent of body/emote-slot drafts, and gates Save on completed geometry/textures and the selected pose. Original layout#46670, preview#46901, settings#46473 and zoom/input#46776–46779/#46827/#46829 determine the panes/cutout, quadratic zoom, wheel steps and touch-span mapping. Native ratio-only Zoom events follow their provided factor; physical touch/trackpad parity is not established.

Save is user-triggered PATCH v4/avatar with only UpdateThumbnailCustomizations and both original Closeup/FullBody models. Acceptance requires success, no invalid customizations and a fresh matching readback. Rejection/mismatch preserves the draft; unavailable verification locks Save until Reload. Replaced-session events cannot be accepted; verified success alone requests Profile portrait refresh. The reused Game account is created empty and is never restored/signed in: poll_assets keeps its asset client anonymous; explicit authenticated delivery remains in the bounded preparation layer. This source audit is not a live dual-account test.

Actual Linux native testing covers four owned poses, drag/wheel/Reset, Reload retention, portrait/narrow controls and Back/Keep editing/Discard. A15px drag now yields45degrees instead of including approach motion. Reset restores crop(102,72,474,446) exactly; Reload retains camera/pose but differs by68 pixels in that crop. A second Escape originally left the discard modal open; a failing controller regression and actual native capture reproduce it, and the corrected run dismisses it while retaining the draft. Binary129a1f89b277b6661742723d223e27011c9c8e3f9eba484c76218ae3b09cfd89 exits0; complete Avatar/v4 configuration/thumbnail settings and the600-mode session file remain unchanged. Its private verification records exact source hashes and an isolated resource HOME with no overrides or API dump.161 library tests pass in each font mode, including10 photo tests. No Save/PATCH was performed; accepted cloud saving, original activeView/title-back and legacy entry variants, frames/background, remaining rig/animation/policy cases and authenticated Windows/device/two-account behavior remain unverified. No WebView was instantiated/tested.

Follow-up source audit distinguishes the new editor's emotes/combined/frames active views (bundled21 #46653/#46729/#46996, gated by FFlagEditProfileFramesEnabled/mode) from legacy Emotes/Camera routes; a mandatory two-step camera flow is not established. Thumbnailing3545 #70/#73 limit face clearing/emote loading to R15. Preparation now carries its already-known rig type into the photo scene: R6 retains neutral geometry/authored facial values and does not fetch/apply an R15 emote. Default selection completes through the existing controller without spawning an animation download thread. The failing-before R6 channel test now passes; both font modes have163 passing/15 ignored tests, including17 photo-related tests. All three platform Clippy gates and Linux/Windows binaries pass. A fresh native R15 run (binary ef82c553e63ff3468db32341d78cf9840dab2ea8f6445a4654f72d46b845a23f) verifies Hello/default, drag, second Escape and discard, exits0 and leaves Avatar/configuration/photo settings/env unchanged. Its default-restoration crop differs by22 pixels, with a maximum channel difference of1; it is not pixel-identical. Live R6 accounts, R15-upgrade prompts, remaining mood/tool/curve handling and accepted saving remain unverified.


## API contracts

The official Swagger JSON endpoints require a **trailing slash**:

- `https://avatar.roblox.com/docs/json/v1/`
- `https://avatar.roblox.com/docs/json/v2/`
- `https://avatar.roblox.com/docs/json/v3/`
- `https://inventory.roblox.com/docs/json/v2/`

The legacy wardrobe mutation paths/payloads were checked against these schemas. In particular, v3 outfit updates use **PATCH `/v3/outfits/{id}`**, not `/rename` or `/update` POST routes. Wearing a character reads its details and applies the description. Outfit pagination uses `paginationToken`; inventory uses `nextPageCursor`.

| Operation | Endpoint |
| --- | --- |
| Signed-in avatar | `GET avatar.roblox.com/v2/avatar/avatar` |
| Public avatar | `GET avatar.roblox.com/v2/avatar/users/{id}/avatar` |
| Rules, palette, refinement bounds | `GET avatar.roblox.com/v1/avatar-rules` |
| Editable characters | `GET avatar.roblox.com/v2/avatar/users/{id}/outfits` |
| Outfit description | `GET avatar.roblox.com/v3/outfits/{id}/details` |
| Owned assets | `GET inventory.roblox.com/v2/users/{id}/inventory/{assetTypeId}` |
| Rig type and scales | `POST avatar.roblox.com/v1/avatar/set-player-avatar-type`, `/set-scales` |
| RGB skin colors | `POST avatar.roblox.com/v2/avatar/set-body-colors` |
| Equipped assets + metadata | `POST avatar.roblox.com/v2/avatar/set-wearing-assets` |
| Create character | `POST avatar.roblox.com/v3/outfits/create` |
| Rename/replace character | `PATCH avatar.roblox.com/v3/outfits/{id}` |
| Delete character | `POST avatar.roblox.com/v1/outfits/{id}/delete` |
| Redraw | `POST avatar.roblox.com/v1/avatar/redraw-thumbnail` |
| Avatar/item/outfit thumbnails | `GET thumbnails.roblox.com/v1/users/avatar`, `/assets`, `/users/outfits` |
| Saved-avatar 3D export (login required) | `GET thumbnails.roblox.com/v1/users/avatar-3d?userId={id}` → CDN JSON, OBJ, MTL and textures |
| Unsaved draft2D/3D preview (no account change) | `POST avatar.roblox.com/v1/avatar/render` with fixed thumbnail configuration and draft Avatar definition → bounded CDN image/export |

Avatar reads use v2 RGB colors and character descriptions/writes use v3, preserving custom skin colors rather than converting them to approximate BrickColor IDs. The deprecated v1 public-avatar endpoint returned a six-requests-per-hour rate limit during verification; the client no longer uses it. Online smoke tests can still fail when Roblox returns HTTP 429 and are deliberately excluded from the default offline suite.

Roblox's current schemas mark several v1/v2/v3 avatar/outfit mutations deprecated for **2026-09-21**, recommending v4 replacements. The v4 Swagger endpoint was not available during this implementation. This implementation uses the currently available documented contracts, not guessed v4 payloads.

## Verification

Default `cargo test` is deterministic and does not sign in or mutate a real Roblox account. It covers the real local HTTP transport (CSRF, session rotation, PATCH, redacted Debug and local revocation), rejected credential destinations, canceled login events, wearable limits, layer metadata, outfit serialization, inventory-page merging, stale editor events, draft preservation after character operations/partial failure, responsive headless editor rendering and real pointer-driven Avatar/account navigation.

3D tests cover triangulation, material/texture parsing, UV conversion, normal generation, bounds normalization, invalid geometry, bounded orbit/zoom and stale-user result rejection. An explicit `cargo test native_gpu_ -- --ignored` test renders actual textured geometry through a native Vulkan adapter, reads back pixels, verifies near/far depth occlusion and camera rotation, then verifies old mesh data is cleared. Native X11 pointer drag / Reset were also checked against captured viewport pixels. The signed-out mannequin captures validate the real renderer and controls, not an authenticated user's model export.

Explicit network checks:

```sh
cargo test live_browser_login_challenge -- --ignored
cargo test live_public_avatar_contract -- --ignored
```

The first creates an expiring official login challenge but does not approve it or log anyone in. The second checks live public rules, avatar data, thumbnail decoding and outfit pagination shape. Native Xvfb captures inspect the actual desktop and narrow-window UI.

**Not verified live:** browser approval through a real user's account, OS-keyring persistence on a real desktop, authenticated inventory, 3D export fetching and account-writing operations. No approved Roblox account was available for that end-to-end test. Schema checks and local transport tests are not a substitute for it.
