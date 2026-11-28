# Windows client reference

Reference deployment: **0.748.0.7481526**, `version-2c6fd5e09aaf4cfa`.
Source: official Roblox deployment packages in the local assembled ZIP.

## Verified resources

- `content/fonts/BuilderSans-Regular.otf`, `BuilderSans-Bold.otf`, `BuilderSans-Medium.otf`, and `BuilderSans-ExtraBold.otf` are the client text fonts.
- `ExtraContent/luapackages/Packages/_Index/BuilderIcons/BuilderIcons/Font/BuilderIcons-{Regular,Filled}.ttf` supply the original regular and selected/filled icon glyphs.
- `ExtraContent/models/UniversalApp/UniversalApp.rbxm` contains 4,797 ModuleScripts. Its Source property is binary type `0x1d` (ProtectedString), containing compiled Luau, not readable Lua source.
- Module #4199 is `NavigationRailV2`. Its bytecode string table references vertical layout, primary/secondary items, `NavigationBar` theme colors, and `Size_150` / `Size_400` tokens. Module #4198 is `NavigationBar`; #4200 is `NavigationTab`; #3194 is `home_page`.
- Multiple `Dark`, `DarkAttribute`, `DesktopAttribute`, and `Tokens` modules exist. Module names alone do not establish which experiment or layout the running client selects.
- `content/configs/UniversalAppPatchConfig/UniversalAppPatchConfig.json` identifies patch asset `118593852151835`, version `17574`, and local URI `rbxasset://models/UniversalApp/UniversalApp.rbxm`. The running application may load a newer server-delivered patch.

Model SHA256:

```text
f67ad29ed3fc68bb872dfa059ad9cc7c329771c44d58a2a73865527947912003
```

## File offsets, not function addresses

The official ZIP's `RobloxPlayerBeta.exe` SHA256 is:

```text
dfdae08055af124973b6605f756ef394520164fd381b7287af8612d350f418de
```

| Referenced ASCII string | EXE file offset |
| --- | --- |
| `rbxasset://models/UniversalApp/UniversalApp.rbxm` | `0x6697f40` |
| `discovery-api/v2/home-page` | `0x6ecb348` |
| `HomePageSduiCollectionLayout` | `0x72f6888` |
| `BuilderSans-Regular.otf` | `0x72375a0` |
| `HomePageInteractive` | `0x71b7190` |

In the model, the compressed ModuleScript Name PROP chunk starts at `0x12c90`, and the compressed Source PROP chunk at `0x2f80c`. Individual strings inside decompressed bytecode do not have equivalent direct offsets in the compressed file.

These references help locate app resources and the server-driven homepage system. They are **not** screen coordinates, callable function addresses, or memory-patching instructions. rsblox neither loads nor modifies the Windows executable.

## Home, Charts and avatar implementation evidence

The primary reference is the official Windows **UniversalApp**, not the website. Its `bundled` module (#21) contains these string-table entries (offsets within the decompressed compiled bytecode, **not** EXE offsets or source lines):

| String | Bytecode-string offset |
| --- | --- |
| `recommendationList`, `contentType`, `contentId`, `contentMetadata` | `+0x36b6b`, `+0x36b7e`, `+0x36b8a`, `+0x36b94` |
| `contentMetadata.Game is required` | `+0x36c13` |
| `supportedTreatmentTypes`, `requestIntent`, `topicIds` | `+0xf01d4`, `+0xf01ec`, `+0xf01fa` |
| `discovery-api/omni-recommendation` | `+0x126e41` |
| `sortsPageToken`, `/charts-api/v1/get-sorts` | `+0x127da9`, `+0x127dd8` |
| `ViewportFrame`, `WorldModel` | `+0x947f0`, `+0x94820` |
| `CreateHumanoidModelFromUserIdAsync`, `GetHumanoidDescriptionFromUserIdAsync` | `+0x187990`, `+0x1879cf` |

The client also contains SDUI Home request construction (`HomePageRequest`, `client_capabilities`, `collection_layout`) and the generated `home_page` protobuf module. Its newer `/discovery-api/v2/home-page` is **not** the Omni JSON format. rsblox currently uses the Omni/Carousel path present in the same Windows build; it does not pretend to execute the original server-driven component tree or reproduce every experiment.

Read-only live checks verify public `charts-api/v1/get-sorts` and a second page using the returned `nextSortsPageToken` as `sortsPageToken`, retaining `sessionId`, `device=computer`, `country=all`. Authenticated Home and 3D export remain unverified end to end without an approved account. Anonymous 401/403 responses do not establish their successful response shape.

The official avatar viewport uses Roblox engine character models. rsblox's native wgpu renderer instead consumes the saved-avatar OBJ/MTL export. Removing a false hexadecimal-only restriction on export references is a loader correction, not proof that this export pathway is the Windows client's avatar engine.

## Reproduce the inspection

```sh
python3 -m pip install -r tools/requirements.txt
python3 tools/inspect_client.py ../references/windows/Roblox-Windows-0.748.0.7481526-version-2c6fd5e09aaf4cfa.zip
python3 tools/inspect_client.py ../references/windows/Roblox-Windows-0.748.0.7481526-version-2c6fd5e09aaf4cfa.zip --module NavigationRailV2
python3 tools/inspect_client.py ../references/windows/Roblox-Windows-0.748.0.7481526-version-2c6fd5e09aaf4cfa.zip --module home_page
python3 tools/inspect_client.py ../references/windows/Roblox-Windows-0.748.0.7481526-version-2c6fd5e09aaf4cfa.zip --module bundled | grep -E 'omni-recommendation|charts-api/v1/get-sorts|recommendationList|CreateHumanoidModelFromUserIdAsync'
```

The inspector is read-only. Its string-table decoder targets this deployment's Luau version 14 / type encoding version 3. It does not claim to decompile scripts.

For component instructions, parent/child closures and strict token data extraction (run from `rustudio/`):

```sh
archive=../references/windows/Roblox-Windows-0.748.0.7481526-version-2c6fd5e09aaf4cfa.zip
python3 tools/inspect_client.py "$archive" --paths --filter 'DarkAttribute|LuauForgeChunks'
python3 tools/luau_inspect.py "$archive" --module-id 4199
python3 tools/luau_inspect.py "$archive" --module-id 2437 --proto 0 --scale 1 --table
python3 tools/luau_inspect.py "$archive" --module-id 21 --function AppNavBar
python3 tools/luau_inspect.py "$archive" --module-id 22 --refers-proto 15926 --list-functions
python3 tools/luau_inspect.py "$archive" --module-id 22 --function eLt
python3 tools/luau_inspect.py "$archive" --module-id 191 --table
python3 tools/luau_inspect.py "$archive" --module-id 22 --function hTL
python3 tools/luau_inspect.py "$archive" --module-id 22 --proto 2618
python3 tools/luau_inspect.py "$archive" --module-id 22 --proto 2635
python3 tools/luau_inspect.py "$archive" --module-id 4456
python3 tools/luau_inspect.py "$archive" --module-id 22 --function gez
python3 tools/luau_inspect.py "$archive" --module-id 22 --proto 2857
python3 tools/luau_inspect.py "$archive" --module-id 22 --proto 2858
python3 tools/luau_inspect.py "$archive" --module-id 22 --proto 2862
python3 tools/luau_inspect.py "$archive" --module-id 22 --proto 2842
python3 tools/luau_inspect.py "$archive" --module-id 22 --proto 16178
python3 tools/luau_inspect.py "$archive" --module-id 22 --proto 2828
python3 tools/luau_inspect.py "$archive" --module-id 22 --proto 2679
python3 tools/luau_inspect.py "$archive" --module-id 1021
python3 tools/luau_inspect.py "$archive" --module-id 4237
python3 -m unittest discover -s tools -p 'test_luau_inspect.py' -v
```

The instruction inspector follows the unchanged vendored Luau opcode/AUX declarations. It reports module bytecode hashes and prototype/instruction indices; `--refers-proto` locates incoming child/closure references and `--function` selects a case-sensitive factory name. Numeric module IDs disambiguate duplicate short names. `--table` requires straight-line data construction, with an explicit `--scale` when the original factory takes that argument; it rejects services, arbitrary function calls and conditional code instead of executing or simulating them. In particular, inspect deferred chunk #22 as well as bundled #21: More's actual page/flyout renderers are lazy-loaded there.

## What the first rsblox homepage matches

- Native dark player shell, navigation rail, search, circular connection slots, experience tiles, and full-size experience content pages.
- Actual client fonts and icon glyphs when locally extracted with `tools/prepare_assets.py`; egui text / rustudio's Tabler icons otherwise.
- Real server-returned Home/Charts collections and public experience metadata/ratings/images. Home uses the Windows client's Omni discovery contract for signed-in accounts; Charts and guest browsing use its Charts API. The compiled application contains no seed game selection.

The first screen was estimated. Subsequent instruction-level inspection has now corrected the default rail/top-bar sizes, rail padding, navigation caption weight/size, original icon names and checked variants, and selected Default/Dark colors/opacity. Other layouts, ordering and states still need reconstruction from their original component instructions. Native Linux renders verify our output, not pixel equivalence with the Windows renderer.

More → Settings now reaches a source-mapped legacy desktop list (`src/settings.rs`/`src/menu_list.rs`), not the app-tools modal. Device Preferences includes a real persisted Reduce motion control reconstructed from deferred #2828/#2679 and Foundation Toggle/knob modules. Account/security/payment destinations and the remaining preference/variant mappings are incomplete. Account management and Export log remain reachable through the gear's separate app-tools dialog. See the Settings evidence section in UI-PARITY.md for actual-control, held-pointer and native save/reload coverage.
The all-surface code-based reconstruction inventory is tracked in [UI-PARITY.md](UI-PARITY.md). Its acceptance target does not require official screenshots or a functioning original Windows capture session. Passing public/API/GPU tests alone does not establish complete UI fidelity.

Connections uses actual authenticated friends, requests and presence. Continue is rendered only when returned by Home discovery; it is not filled with example games. No fabricated account balance is displayed. Connections visibility can be changed in Settings; implementation notes remain outside product UI captions. Account sign-in, the web-API Avatar editor and a native 3D saved-avatar mesh viewer are implemented; see [authentication and avatar notes](AUTH-AVATAR.md) and [Home/social/experience notes](SOCIAL-EXPERIENCES.md). Party/chat and joining online games remain unimplemented.
