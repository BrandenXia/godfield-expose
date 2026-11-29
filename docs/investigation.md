# Room inventory investigation

Investigated October 20, 2026. Opponent inventories were confirmed in Training and a controlled two-player private room. Ranked duels and larger rooms were not tested.

## Client data path

Sources: [page and Firebase bridge](https://godfield.net/), [compiled client](https://godfield.net/main.dart.js), and [English item catalog](https://godfield.net/i18n/en.json).

The page exposes modular Firebase functions through `window.firebase`. The Dart client registers an `onSnapshot` listener on `modes/{mode}/rooms/{roomId}` and deserializes:

```text
room.game.players[]
  id, name, alias, team, hp, mp, cp, dead, curses[]
  items[]
    id, modelId, fakeModelId, used
room.game.updateCount
room.game.isOver
```

Relevant symbols in the inspected build:

| Symbol | Role |
| --- | --- |
| `pl` | Registers the Firestore listener. |
| `H.iX` | Constructs the shared room document path. |
| `u4`, `tk`, `tL` | Deserialize the room, game, and players. |
| `kY` | Reads item instance, real model, fake model, and used state. |
| `ty` | Assigns model IDs from one-based catalog positions. |
| `ba.gL` | Uses a positive `fakeModelId` for presentation instead of `modelId`. |

Build fingerprints (SHA-256):

- `main.dart.js`: `764a50524e4b6b3f510415da7128abd8ad99dcb87b45b8572d98ddd96889cabd`
- `i18n/en.json`: `bb1b433ba6d336765589aec940cca0bac8b7c0bdcee33969c207a17365509188`

## Controlled observations

In Training, a test player and the opposing bot each had nine positive real model IDs in a non-cached initial room snapshot.

In a private room, two independent browser profiles signed in as test identities, selected Solo, and started a battle. Each client received a non-cached snapshot at update 1 containing the same two players and nine real item IDs per player. The test compared both normalized player arrays for deep equality and checked that all real model IDs were positive. The extension displayed both hands.

Raw room captures, browser profiles, account identifiers, and room passwords are excluded from this repository. Reusable automated tests use deterministic local fixtures and do not join live games.

## Extension behavior and limits

The extension observes the game's existing room subscription and passes the original snapshot object to the original callback. It makes no additional database reads or writes. It copies the fields needed for the display while omitting account IDs, room codes, chat, and unrelated documents. Leaving a room clears the display; JSON export occurs only when explicitly requested.

The panel receives a normalized snapshot through a same-window message. The page can forge that message, so the panel is a convenience display rather than an authenticated evidence channel. Text rendering uses `textContent` and bounded collections.

Version 0.2.0 bundles 296 official item names in eight languages. It observes the catalog URL requested by the game to follow the selected language. Item artwork loads from God Field's public image URLs. Missing or zero IDs stay unknown, and IDs outside the bundled catalog are labeled unmapped. Cached snapshots carry a stale-data label.

The implementation depends on the current `window.firebase` bridge and room schema. Site updates may break it. The source data model alone is insufficient to prove exposure in an untested mode; the server could omit or replace IDs before delivery.

## Native hover verification (October 22, 2026)

Version 0.3.0 associates native player tags and item cards with the Dart view objects retained by their event callbacks. The adapter reads own data fields without invoking the callbacks or getters. Listener registration still receives its original arguments. Player views supply the game-local player ID and name; item views supply the item instance ID, real model ID, and apparent model ID. The isolated UI validates these fields against the current normalized room snapshot before displaying a preview.

In a live Training game, hovering the opposing bot’s native name tag displayed its nine-item hand. Hovering a native card displayed its matching real item. No human room was joined for this check. A natural dream event was not observed in that live game.

Deterministic browser fixtures use the observed Dart callback/view structure to test dream previews: two native cards have the same apparent model but different real models, and each preview shows the correct real item. The tests also cover duplicate player names, reordered cards, item updates, absent/stale items, node removal, room exit, keyboard navigation, pinning, and unchanged game click handling. These fixtures establish adapter/UI behavior rather than exposure in additional game modes.

Native hover support depends on the current compiled client’s field layout. If that layout changes, the full inventory panel remains the fallback. Browser profiles and diagnostic traces from the live check are not published.

## Combat analysis (October 22, 2026)

Version 0.4.0 adds comparisons from the real hovered item owner’s perspective. The snapshot adapter additionally retains bounded public team numbers (0–4) and recognized curse names. Team 0 means solo; players on the same nonzero team and eliminated players are excluded. Missing team data remains unknown. No account identifiers are needed to identify an item’s owner; ambiguous native item matches require explicit selection.

The public [English catalog](https://godfield.net/i18n/en.json) and [compiled client](https://godfield.net/main.dart.js) were checked again. Their item metadata and the client fingerprint match the earlier investigation. Relevant rules:

- `texts.elementDescriptions` defines opposite defenses for fire/water and wood/stone, light bypass, and darkness causing HP 0 when damage gets through. `texts.reference.lightNote` permits light defense as a substitute.
- `A.aN.kO` checks ordinary defense eligibility. `A.aN.e1` selects reflection, bouncing, or blocking by attack category; weapon-specific effects require a non-elemental attack. `reflectAnything` applies regardless of category.
- `ev` restricts selection under Flash, permits element-filtering responses, and permits a cost-waiver item immediately after a miracle. `A.la` calculates miracle costs with that waiver. The official reference says performed miracles are reusable.
- `A.tw` and `A.l9` show how attack additions and element combinations can change a result. This release deliberately evaluates base items rather than enumerating those combinations. Add-on-only items and filter/counter effects are labeled conditional instead of treated as guaranteed protection.

Unit tests exercise ordinary and special defenses, elemental exceptions, darkness, counters, current-MP attack strength, Flash, MP shortages, cost-waiver conditions, solo/team filtering, and concealed data. Chromium fixtures cover both distributions, native dream cards, owner ambiguity, translated names, live snapshot updates, pinned panel previews, and viewport bounds. No new live combat outcome or server damage calculation was tested for this feature.

## Direct dream and fog presentation (October 22, 2026)

Version 0.5.0 replaces the dream comparison popover with native card reveals. `visibility.js` recognizes the current item-view prototype (`A.aC`), replaces its disguise artwork with the known real model’s artwork, clears only the local disguise-view fields, and refreshes native stats. The ordinary `gL()` model selection then uses the real model for details, sorting, and item selection. Clearing the removed disguise wrapper also prevents later reveal animations from using a detached element. Original snapshot `modelId`/`fakeModelId` fields and item instance IDs remain unchanged.

For the current player-view prototype (`A.c5`), fog masking (`em`) and fog transitions (`aI`) are routed through the native reveal path. The underlying status nodes stay attached, and already available targeting buttons are kept on the visible nameplate. This does not create target buttons outside the game's normal selection phase. The fog screen image is hidden with a scoped style. Existing curse records, command construction, and command submission are not patched.

The public client’s `A.jQ` command path submits `targetPlayerId`; the official fog description says enemy targeting is random while fog is active. Restoring a visible, selectable nameplate therefore does **not** establish that the server honors the chosen target. Server-side fog removal is outside this implementation.

Browser fixtures for both distributions verify native artwork/stats, real-name fallback, original snapshot identity and curse preservation, unchanged item clicks, repeated fog transitions, updated status text, active/inactive target buttons, and unsupported views. In an isolated live Training session, a disguise was simulated on an actual native item view and fog was requested on an actual opponent view. The real artwork/stats appeared, the opponent status stayed visible, and its existing target button could be clicked without a page error. No attack was submitted. This verifies the native presentation path, not a naturally occurring dream/fog event or the server’s target resolution. The adapter depends on the current compiled client’s view layout and method names.

## Dream/fog compatibility repair (November 12, 2026)

The current [compiled client](https://godfield.net/main.dart.js) has SHA-256 `5ece06c224b6a7a5d877eb45d22ea18b82a03aaf1b7161cbbdf6a1e23ceab2cd`. Its item and player view fields still match the adapter, but several method names changed:

| Role | October client | November client |
| --- | --- | --- |
| Item initialization | `hn` | `hm` |
| Item reveal animation | `dk` | `dj` |
| Player fog mask | `em` | `el` |
| Player target availability | `si2` | `si1` |
| Player status initialization | `fs` | `fq` |
| Player view initialization | `iT` | `iS` |

The adapter required every October method name, so it silently skipped dream and fog handling on the November client. The old fixtures continued passing because they only modeled the October names. Version 0.7.2 recognizes both complete method layouts and wraps the matching initialization and fog-mask methods; the model/stat methods (`gL`, `bH`) and fog animation (`aI`) remain unchanged. Unsupported layouts still leave the native UI intact.

The browser regression fixture now runs both layouts against both distributions. Before the fix, the November fixture failed to reveal the first dream card. After the fix, all four combinations pass artwork/stat, click, snapshot preservation, fog transition, status update, target availability, and animation-return checks. This repair was verified against the public client source and local browser fixtures, without joining a live match.

## Local full-information bot advisor (November 28, 2026)

Version 0.8.0 integrates the supplied `godfield-bots` checkout at `8b82626167f408147a9797d0c43819b8bf36fd76`. The upstream Rust engine and learned models are vendored without changes and compiled to WebAssembly. The browser adapter uses its exact-hand search mode, preserves all received player inventories and pending attacks, and disables Dream disguise sampling. The new panel names the acting player and presents the recommended ordered card selection, target, Exchange allocation or purchase answer, alternatives, and full sanitized decision input. It does not submit commands.

The public client checked for decision-field mapping has SHA-256 `ff77fdd0f7758f6c3c87121bba3902ec8e3d848baa8f04ba7064d6ef35fdfd2b`. It also renamed item initialization to `ho` and player status initialization to `fs`; both verified layouts are added to native visibility handling alongside the October and November 12 layouts. The official item catalog retains the same combat metadata and one-based ordering, with renamed sprites for models 19, 26, and 117. Guardian and devil appearance metadata are now included for the engine.

Verification uses the actual WebAssembly binary in Node and both browser distributions, with local fixtures for winning attacks, opposing hands, Dream/Fog, defense, buying, teams, dead-source attacks, refills, stale/cached state, translations and responsive UI. No live game was joined or move submitted. Details and remaining simulation limits are documented in [the engine integration notes](../bot-engine/README.md).

## Fog compatibility repair (November 28, 2026)

Version 0.8.1 removes fog detection's dependency on unrelated status and target-method names. The published v0.7.2 still expected `fq`, whereas the current player status method is `fs`, causing it to skip the fog patch. Detection now checks the native player DOM hierarchy, identity fields, and the two fog operations it actually wraps (`el`/`em` and `aI`). Unknown shapes remain untouched. Dream handling also includes the current `ho` initialization method.

Browser regressions cover the October, November 12, and November 28 clients plus a profile with renamed status/target methods, in both distributions. An additional offline smoke test runs the actual fingerprinted November 28 compiled client with game startup disabled, checking repeated native fog animations and target-button availability. To reproduce with a saved copy of that public client, run `node scripts/native-fog-test.cjs /path/to/main.dart.js`. This test blocks remote requests and does not join a match. Install the updated userscript (or reload the unpacked extension), then reload God Field to replace the old page hooks.

## Solo-duel advisor repair and move highlights (November 28, 2026)

Version 0.8.2 fixes `No recommendation: Missing or invalid team`. The native client's `A.pY` defaults an absent/null team to solo (`0`), and the upstream bot adapter likewise uses `player.team or 0`. Our snapshot adapter retained `null`, which failed the engine's numeric team validation. Normalization now uses solo for absent/null fields while retaining rejection of malformed explicit teams. The regression reproduces the previous failure and verifies attack and defense recommendations using the actual WebAssembly engine.

The advisor also highlights its selected move in the panel and marks native cards in command order plus the recommended target. A read-only target enumeration supplies validated native identities across the extension's worlds. Cards require an unambiguous match to the acting player's inventory; virtual cards and ambiguous ownership stay in the panel. Markers add only CSS attributes, do not intercept clicks, follow replaced nodes, and clear on stale, pending, invalid or disconnected state. Browser tests cover both distributions, solo defaults, single and multi-card defense, selection order after DOM reordering, ambiguous cards, replaced nodes, pending-write cleanup, and original game click handling. No live match was joined or move submitted.

## Confidentiality implication

In the tested private mode, both clients receive the same stored player array, including opponents' real model IDs. Keeping those items secret requires omitting them from shared participant-readable data; hiding them in the UI does not remove data already delivered to a client.
