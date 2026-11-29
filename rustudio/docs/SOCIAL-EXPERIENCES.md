# Connections and experience content pages

Run Cargo commands from the `rustudio/` application directory. The preserved upstream project is `upstream/`; it is not the player application entry point.

## Home and Charts

The runtime fixed selection and fabricated Continue row have been removed. Test-only experience fixtures are compiled only under `cfg(test)`.

- Signed-in **Home** posts to `apis.roblox.com/discovery-api/omni-recommendation` with `pageType=Home`, a fresh UUID `sessionId`, supported `Carousel` treatment and an optional returned `nextPageToken`.
- It uses `sorts[].topic`, `topicId`, `recommendationList` and `contentMetadata.Game`. Collection and experience ordering come from Roblox, including **See All**. IDs accept the number/string forms explicitly handled by the inspected Windows models. Missing counts/ratings stay unavailable. `recommendationList` may be absent or null for a sort; such a sort is skipped, not allowed to invalidate the whole Home page. Non-array values remain schema errors.
- **Continue** exists only if Roblox returns that collection. Non-experience sorts are not converted into fake game cards.
- **Charts** and signed-out Home browse `apis.roblox.com/charts-api/v1/get-sorts?sessionId=…&device=computer&country=all`. Pagination sends the returned `nextSortsPageToken` as `sortsPageToken` alongside the original parameters. This is public exploration, not a personal Home/history substitute.
- **Load more** appends/merges real server collections. There is no local ranking by player count and no hardcoded fallback on errors. Collection-specific See All retains its own game ordering, not another sort's ordering.
- Metadata/icons are fetched only for visible cards, in bounded batches, through the existing public API and anonymous CDN loaders. Offline starts empty; UI reports offline/loading/error/retry states.
- Account/session generations clear personal feed data and reject stale pages and images. The search field and genre chips filter loaded experiences rather than claiming global Roblox search.

Both service paths are present in the inspected Windows UniversalApp bundle. See [Windows reference evidence](CLIENT-REFERENCE.md) for bytecode offsets and the distinction from the newer SDUI Home endpoint. The public Charts first/second-page contract is live-tested; authenticated Home is implemented but not verified with an approved account.

## Connections

Home's Connections row and the **Connections** navigation page use the signed-in account, not a sample friends list. Signed-out users see the login action and no invented connections. The page includes:

- **Connections:** actual friends, names/display names, headshots, presence, total count and cursor pagination.
- **Requests:** incoming requests with Accept / Ignore actions and pagination.
- **Find people:** explicit submitted search, relationship state, request / accept actions and pagination.
- In-client Profile navigation and confirmed removal of a connection.
- Refresh of friends/requests/current submitted search, plus a 60-second presence refresh for loaded connections.

All HTTP runs in workers. Session generations reject old-account pages, images, presence and mutation results; search revisions additionally reject superseded query results. Local logout revokes subsequent authenticated requests and clears account-specific state. Already transmitted mutations cannot be withdrawn.

Roblox privacy settings determine whether a location/presence is returned. Missing presence is not presented as an invented online state. CAPTCHA / security failures remain errors and can be completed through the official profile/browser; the client does not bypass them. Party, chat, voice, blocking and outgoing-request cancellation are not implemented by this Connections page.

### API evidence

Contracts were inspected through the official `https://friends.roblox.com/docs/json/v1/` schema and corresponding users/presence/thumbnails schemas. The original Windows UniversalApp bytecode strings were also inspected to verify friendship mutation route names.

| Operation | Endpoint |
| --- | --- |
| Paginated friends | `GET friends.roblox.com/v1/users/{account}/friends/find?limit=50&userSort=2&cursor=…` |
| Names for returned IDs | `POST users.roblox.com/v1/users` with `userIds` and `excludeBannedUsers` |
| Count | `GET friends.roblox.com/v1/users/{account}/friends/count` |
| Incoming requests | `GET friends.roblox.com/v1/my/friends/requests` |
| People search | `GET users.roblox.com/v1/users/search?keyword=…&limit=10` |
| Relationship statuses | `GET friends.roblox.com/v1/users/{account}/friends/statuses?userIds=…` |
| Presence | `POST presence.roblox.com/v1/presence/users` with batches of user IDs |
| Headshots | `GET thumbnails.roblox.com/v1/users/avatar-headshot` |
| Request | `POST friends.roblox.com/v1/users/{person}/request-friendship` |
| Accept / ignore | `POST friends.roblox.com/v1/users/{person}/accept-friend-request`, `/decline-friend-request` |
| Remove | `POST friends.roblox.com/v1/users/{person}/unfriend` |

Friends-find pagination accepts the documented `pageItems` / `PageItems` and `nextCursor` / `NextCursor` response casing. Other lists use `data` / `nextPageCursor`. Friends and incoming requests consume identity IDs and share canonical Users name enrichment, preserving service order rather than depending on legacy request-name fields. Mutations use the existing Roblox-only authenticated transport and CSRF rotation, not a second credential implementation.

## Full-size experience page

Clicking the **thumbnail or name of an experience card** navigates to a full content page, not a small modal. The page keeps the app navigation/header, with Back / Escape navigation. It adapts from a wide gallery + summary layout to stacked panels on narrow windows.

- Real 768×432 screenshot gallery with previous/next and direct image selection.
- Game icon, title, linked creator, current players and loaded approval ratio.
- **About:** description, players, favorites, visits, server size, creation/update dates and genre.
- **Store:** actual game passes, availability/prices when returned, pagination and official browser links. Purchases are not performed inside this client.
- **Servers:** actual public-server player counts, capacity, returned ping and pagination.
- Account-backed favorite read/write with a verification read after writing.
- Refresh and visible loading/error/retry states; stale results cannot replace a newly opened experience or another account's favorite state.

**Play and Join remain disabled:** fetching a real server list does not implement Roblox game joining. No launch/join success is simulated.

### API evidence and reference limits

The inspected original `experience_details_page` belongs to Roblox's server-driven UniversalApp UI. The reconstructed layout uses its full-page content structure and existing client theme/fonts; exact original pixel measurements and experiment-specific SDUI layouts have not been verified against a running official client screenshot.

| Data | Endpoint |
| --- | --- |
| Metadata | `GET games.roblox.com/v1/games?universeIds={id}` |
| Gallery | `GET thumbnails.roblox.com/v1/games/multiget/thumbnails?universeIds={id}&countPerUniverse=10&defaults=true&size=768x432&format=Png&isCircular=false` |
| Game passes | `GET apis.roblox.com/game-passes/v1/universes/{id}/game-passes?passView=Full&pageSize=50&pageToken=…` |
| Public servers | `GET games.roblox.com/v1/games/{place}/servers/Public?sortOrder=Asc&limit=10&excludeFullGames=true&cursor=…` |
| Favorite | `GET` / `POST games.roblox.com/v1/games/{id}/favorites`, POST body `{"isFavorited":true}` |

The old `games.roblox.com/v1/games/{id}/game-passes` route returned 404; the working game-passes service above is used instead. Gallery/model/headshot files use shared bounded anonymous HTTPS Roblox-CDN loading; session cookies are never forwarded to image/model URLs.

## Export log

Open **Settings → Export log**. Desktop opens a native Save As dialog; Android opens the system share/export chooser with a read-granted `content://` text attachment. Its non-exported FileProvider exposes only the generated `cache/logs/` file, never the credential store; no storage permission is required.

Android export retains the actual `AndroidApp`/Activity passed from `android_main` and uses `activity_as_ptr()` for the `MainActivity.exportLog` JNI call. The `ndk-context` handle is an `Application`, not that Activity. A failed JNI call clears its pending Java exception before returning a safe error; otherwise the native worker can terminate the app with `NoSuchMethodError`. A real desktop-JVM regression reproduces the missing-method failure and verifies that subsequent JNI calls still work. This does not substitute for running the chooser on an Android device.

Diagnostics retain up to 2,000 events in memory: application version/platform, method, endpoint route, HTTP status/timing, JSON syntax location, schema model, whitelisted field path/received JSON type, discovery counts and 3D loading states. Query strings, URL userinfo, numeric/long path identifiers, headers, request/response bodies, cookies, CSRF tokens, rejected string values and arbitrary server dictionary keys are not recorded. Logs are written/shared only after the user chooses Export; Android's chooser opening is not reported as a completed save.

Schema errors now identify their endpoint/field instead of only saying `unexpected response format`. For incoming requests, legacy nullable name/display-name properties no longer have to deserialize into a Person; canonical Users data supplies names. Loader tests cover opaque/prefixed 3D paths, URL texture-name matching and refusal of non-CDN/HTTP/credentialed downloads. An authenticated 3D export still needs a real-account reproduction before claiming end-to-end compatibility.

## Verification boundaries

Default locked tests cover discovery collection ordering/number-or-string IDs, no invented startup history, stale account/search/feed/image results, nullable incoming-request identity fields, opaque 3D references/material matching, credential-redacted log files, pointer-driven thumbnail/collection navigation, full-width content rendering, tabs and Back navigation. Read-only `cargo test live_discovery_contract -- --ignored` verifies public Charts first/second pages; `live_experience_contracts` checks public metadata/store/servers. Native Linux Home, Charts, collection See All and Settings screenshots were visually inspected. Real X11 pointer/keyboard input drove Settings → Export log → GTK Save As, producing a non-empty diagnostics text file. Android Java/Rust compilation, Lint, signature/alignment and the compiled landscape/FileProvider manifest were checked; its chooser was not run on a device.

No approved account was available to test a real user's friends/requests, presence, friendship writes or favorite changes end to end. Contract checks and local authenticated-transport tests are not a substitute for that verification. Android package/build checks likewise do not establish physical-device UI or authenticated behavior; no emulator is used.
