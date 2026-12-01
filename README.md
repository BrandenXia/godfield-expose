# God Field Room Inspector

[![Checks](https://github.com/BrandenXia/godfield-expose/actions/workflows/ci.yml/badge.svg)](https://github.com/BrandenXia/godfield-expose/actions/workflows/ci.yml)

A Chrome/Edge Manifest V3 extension and Tampermonkey userscript that display player inventories present in the God Field room snapshots your tab already receives. They show a God Field-style grid of original item images, translated names and stats, model IDs, and unavailable/concealed items. Dream cards display their real item directly, and fog no longer hides native opponent status tags.

**Verified:** in a controlled private match, two separate test clients received identical full nine-item hands for both players. Training mode also exposed the opposing bot's hand. Ranked duels were not tested.

The current public client deserializes `room.game.players[].items[]` from a shared Firestore room document. See [the investigation](docs/investigation.md) for evidence and verification limits. The extension cannot recover IDs the server does not send.

<img src="docs/images/preview-ja.png" alt="Room Inspector showing a nine-item hand with original artwork and Japanese item names" width="400">

## Install

Choose either the extension or the userscript for a tab.

### Chrome/Edge extension

Download the extension ZIP from [Releases](https://github.com/BrandenXia/godfield-expose/releases/latest) and extract it, or clone this repository.

1. Open Chrome's extensions page (`chrome://extensions`) or Edge's (`edge://extensions`).
2. Enable **Developer mode**.
3. Choose **Load unpacked**, then select the extracted folder containing `manifest.json` (or this repository's `extension` folder).
4. Open or **reload** [godfield.net](https://godfield.net/) and enter a game.
5. Hover a player’s name tag to see their hand, or hover a combat card to see enemy matchups. The full inspector starts collapsed at the lower right; use **+** or **Alt+I** to open it.

**Updating an existing install:** replace the extracted extension files (or keep using this repository's `extension` folder), click **Reload** on the extension card, then reload God Field.

No build, npm install, account permissions, or background service is required. The extension runs only on `https://godfield.net/*`. For ZIP installation, extract the release ZIP and load the extracted folder containing `manifest.json`.

### Tampermonkey userscript

1. Install [Tampermonkey](https://www.tampermonkey.net/) for your browser.
2. On Chrome 138+, open Tampermonkey's extension details and enable **Allow User Scripts**. On older Chrome or Edge versions that use it, enable **Developer mode** on the browser's extensions page. Follow Tampermonkey's [userscript permission instructions](https://www.tampermonkey.net/faq.php?q=Q209) if the browser requests additional permission.
3. In Tampermonkey's **Dashboard → Settings**, set **Config mode** to **Advanced**, then set **Content Script API** to **UserScripts API Dynamic** and save. This enables the early execution needed to intercept the game's first room subscription. Tampermonkey's [Content Script API documentation](https://www.tampermonkey.net/documentation.php?q=content_script_api) explains which modes support `document-start`.
4. Open [godfield-room-inspector.user.js](https://raw.githubusercontent.com/BrandenXia/godfield-expose/main/userscript/godfield-room-inspector.user.js) and choose **Install** in Tampermonkey. If the link opens as text, create a new script in Tampermonkey, replace its contents with that file, and save.
5. Open or **reload** [godfield.net](https://godfield.net/) and enter a game. The same **Room Inspector** panel appears at the lower right.

The userscript is self-contained, runs only on `https://godfield.net/*`, and needs no build or remote script dependencies. It requests `document-start`, page-context execution (`@sandbox raw`), and no privileged userscript APIs (`@grant none`). The hook must run in the game's JavaScript context before its room listener starts; if the panel stays at “Game hook not ready,” check the settings above and reload. A browser or site policy that prevents page-context execution can prevent the hook from working.

**Updating an existing install:** reopen the userscript link and confirm the update in Tampermonkey, then reload God Field.

**Fog/Dream compatibility:** use v0.8.1 or newer with the November 28 client. Older v0.7.2 installs can still show the inspector while silently missing the native visibility patch. Reloading the game alone does not update the installed script.

## Hover previews

- **Player name tags:** hover a native name tag to see that player’s items and HP/MP/CP. The preview follows the tag and updates with received room snapshots.
- **Dream items:** the native card directly shows the real artwork and stats. No dream comparison popover is needed; ordinary item hover still shows combat matchups. A missing sprite falls back to the real item name.
- **Fog:** opponent name tags, HP/MP/money, and the game’s available target buttons remain visible. Fog’s visual screen overlay is hidden. **The server may still randomize the target while the fog curse is active.**
- **Combat matchups:** attack previews show each opponent’s compatible defenses; protection previews show enemy attacks and whether that protection covers them. Dual-purpose items show both.
- **Name labels:** native names get rule-based colors and badges for notable items, zero printed DEF, and low HP. Open the inspector → **Name labels** to edit the text rules, preview them, and apply. Settings persist in this browser. See the [rule reference](docs/name-rules.md).
- **Keep a preview open:** move into it to inspect the cards, or select **Pin**. Select **×** or press **Esc** to dismiss it.
- **Keyboard:** tab to a player tag or card for its preview. **Alt+I** toggles the full inspector.
- **Full inspector:** select **+** at the lower right to browse every player, change the item language, or save JSON. Its combat cards also offer enemy matchup previews.

<img src="docs/images/hover-player.png" alt="Hovering an opponent’s name tag in Training shows their nine-item hand beside the game" width="800">

## Combat matchup analysis

Hover a native game card or a card in the expanded inspector. The preview opens directly to combat analysis, without repeating the hovered card’s image or description. Noncombat cards do not open a preview. Comparisons use the real item and the other hands already received by your tab:

- **Attack items:** compatible protection grouped by opponent, including ordinary DEF, reflection, bouncing, blocking, counters, and element filtering. A summary shows combined compatible DEF, or the best single defense when Flash limits the defender to one item.
- **Protection items:** revealed weapon attacks, offensive miracles, and attack add-ons, including attacks that bypass the hovered protection. Results distinguish full coverage, partial coverage, incompatible elements, and effects that need a combination.
- **Availability:** MP costs and insufficient MP are shown; a cost-waiver item is marked as conditional. Performed miracles remain usable. Eliminated players and known teammates are excluded.
- **Identity:** comparisons use the hovered item’s owner, shown above the results. Inspector cards carry an explicit owner. If a native card matches multiple hands, choose its owner instead of guessing. Missing inventories and invalid teams are labeled; absent/null teams mean solo, matching the native client.

Names and element labels follow the selected item language; analysis explanations remain in English. Pinned previews refresh as inventories, MP, and curses change.

These are **base item comparisons**, not a damage forecast or exhaustive search of combinations. They cover elemental compatibility, category-specific reflection/blocking, darkness lethality, and the Flash defense limit. Attack combinations, direct HP-changing effects, most curse/guardian interactions, and random or conditional effects are not simulated. Counter items do not imply damage prevention. Concealed or unmapped items can hide additional options. Rules are based on the current public client and official catalog; see [the investigation](docs/investigation.md#combat-analysis-october-22-2026).

## Custom player name labels

The shipped presets highlight 升天弓 / Ascension Bow, 太阳守护 / Sun Amulet, Super Mirror, God Shield, zero printed DEF, and low HP. Rules accept official item names in any supported language or numeric item IDs:

```text
has("升天弓") => #b13978 "{item}"
has("太阳守护") => #986200 "{item}"
def == 0 => #b53535 "DEF 0"
```

The first matching rule sets the name color; all matches add badges. Combine conditions with `and`, `or`, `not`, and parentheses. **DEF 0** means zero printed DEF, not absence of reflection or blocking. Concealed/missing inventory does not count as zero. Open **Name labels** for a live draft preview, error messages, a disable switch, and preset reset. [Full syntax and examples](docs/name-rules.md).

<img src="docs/images/name-labels.png" alt="Custom name colors and translated item badges beside native player names, with the text rule editor and live preview" width="800">

## Probability dashboard

Click the **chart icon on the right edge** (or inspector → **Odds**) to open the Bayesian dashboard beside the game. Icon tabs switch between gift odds, manual event chances, and settings; item artwork appears beside the forecasts. Close it with **×** or **Esc**; observations continue while it is closed.

It ranks next-gift probabilities using the published item weights and explicit gift events observed by your tab. Track an item to see its rate, 95% credible range, and chance of appearing at least once in the next several gifts. Opening and later gift pools stay separate; prior strength is adjustable.

A **manual event calculator** estimates yes/no outcomes from a prior and success/failure counts you enter. Item names follow your selected language, and search accepts all eight translations. Counts stay in memory; dashboard settings persist. You can export aggregate estimates as JSON.

These are probability estimates under a stable-distribution assumption, not seed recovery or a guaranteed next-item prediction. Cached snapshots, duplicate versions, and missing event batches do not become new draws. See the [model, collection rules, and limitations](docs/probability-dashboard.md).

<img src="docs/images/probability-dashboard.png" alt="In-game probability sidebar with icon navigation, item artwork, and Bayesian gift forecasts" width="480">

## Item languages and artwork

**Auto** follows the official catalog that the game loads, including when the game removes `?lang` from the URL. Before that request completes, the extension uses the same URL/browser-language preference order as the game. Choose a language in the panel to override it for this tab:

English, Français, 日本語, 한국어, Português, Русский, 简体中文, 繁體中文.

All 296 item names, category labels, and stat labels come from the game's official catalogs, bundled in all eight languages. Revealed dream items use the real item’s translated name. Extension controls and status messages remain in English.

The panel uses the game's mint/green palette and displays a three-column card grid (two columns on narrow screens). Item artwork loads lazily from the original `godfield.net/images/items/` URLs. A missing image shows a question mark while retaining the item name. Concealed IDs do not borrow the disguise's image or imply a known real item. Hover or focus a combat card for enemy matchup analysis.

## Reading the panel

- Item name and `#ID`: the received **real `modelId`**, resolved against the selected official language catalog.
- **Unknown / concealed item**: no positive real model ID was provided. The extension does not infer one from the fake ID.
- **Unmapped item**: the server provided an ID missing from the bundled catalog.
- **Unavailable**: the snapshot omitted that player's item array. This is different from an empty inventory.
- **Cached, may be stale**: Firestore supplied a cached snapshot.
- **Save JSON**: explicitly download the currently displayed normalized snapshot. Account IDs, private room codes, and chat are excluded.

All players are shown, including you. Player IDs are game-local indices; the extension deliberately does not capture account IDs to identify your row. The last snapshot remains visible after a game ends and is cleared on leaving the room. Reloading the tab clears received game state; saved name rules and dashboard preferences persist.

## How it works

### Move advisor (v0.8.0)

Open the bottom-right **Room Inspector → Move advisor** to see the best evaluated move for the player currently making a decision, including the ordered cards, target, and any Exchange allocation or purchase choice. The advisor shares the inspector with items and name-label settings; **Back to items** returns to the cards. Collapse the inspector to reclaim space; analysis and native move highlights continue. **Alternatives & full information** expands the candidate scores and every player's received hand, HP/MP/money, team, curses, and guardian. Item names follow the inspector's language setting.

In v0.8.2, solo/1v1 players with absent or null team fields are correctly treated as solo. The best move is highlighted in gold in the panel. Matching native cards get gold outlines and numbered selection-order badges, and the recommended target gets a teal outline. Highlights clear while waiting for fresh advice or leaving the room. Cards with ambiguous ownership and virtual Discard/Sacrifice actions remain in the panel; native highlights never guess which hand a card belongs to.

The advisor runs the Rust engine from [godfield-bots](https://github.com/xu-shawn/godfield-bots) locally in a WebAssembly worker. It uses **all received hands and real Dream identities**. Standard search evaluates up to ten heuristic candidates with 32 simulations each. **Explore more moves (experimental, slower)** screens up to 128 moves against the actual hands, preserves the standard shortlist, and adds up to six alternatives for fresh evaluation. An added move must exceed the standard recommendation by more than five model-value points. The option is off by default: [paired benchmarks](docs/advisor-search-benchmark.md) have not established stronger play. Unknown cards or incomplete inventories prevent a recommendation; cached, stale, and disconnected states clear the previous one. It identifies the acting player explicitly, so you can also inspect another player's decision.

In v0.9.0, **Advisor model → Retrained (experimental)** selects newly fine-tuned duel/multiplayer networks and a retuned policy. Training, validation and test games all preserve actual hands; complete games are kept in separate splits. The new networks have modestly lower held-out prediction error, but stronger match play is not established. **Original** remains the default. The model choice is saved locally, works with either search setting, and keeps the same full-information view and native move highlights. See the [training method, results and reproduction instructions](docs/fullinfo-training.md).

Recommendations are advisory: no move is clicked or submitted. Model values are estimates, and the bounded search is not a guarantee of the optimal move. Fog still allows server-side target randomization. No Python installation, running bot service, extra database reads, or external analysis requests are needed. See [engine integration and build instructions](bot-engine/README.md).

`hook.js` observes the existing Firebase room listener in the page's MAIN world. `snapshot.js` copies only the required game fields. The isolated `panel.js` renders these fields in a shadow DOM panel. The extension makes no extra database requests or server writes and has no telemetry. Rules and preferences are saved locally; received game observations are not automatically stored. The game receives its original snapshots; only supported local view objects are adjusted for visibility. Bundled catalogs supply 296 item names in eight languages without additional catalog requests. `locale-hook.js` observes successful game catalog fetches without reading response bodies or changing the returned promise. Original item images load from God Field as needed; the extension never sends inventory snapshots to another service.

The userscript bundles the same source files and catalogs into one file. Its hook and shadow DOM panel both run in the page's MAIN world; the extension retains its isolated panel.

`matchups.js` compares item metadata with received inventories, team assignments, MP, and recognized curses.

`probability.js` collects explicit gift observations and calculates Dirichlet/Beta posteriors. `probability-dashboard.js` renders the in-game dashboard sidebar and its manual event calculator.

`visibility.js` reveals known dream items in their native cards and suppresses native fog masking. It preserves received curse/item records and the game’s existing command handlers. It neither removes server-side curses nor guarantees a chosen target under fog. Unknown client view layouts are left alone.

`targets.js` associates native player tags and cards with their Dart view data; `hover.js` validates those associations against the received snapshot and renders previews. It does not identify cards by their image or screen order. This adapter depends on the current compiled client’s view layout; if a site update breaks native hover previews, the full inspector remains available.

The hook depends on the public `window.firebase` bridge and current room schema. It is not compatible with native mobile apps. If the panel stays at “Game hook not ready,” enable the extension before reloading. If it reports an unrecognized format, the site's schema may have changed. If opponents show unknown items, their real IDs were not received; this is not an installation error.

## Development

Use Node.js 22+ and Python 3. The installed extension has no npm dependencies.

Run the dependency-free unit tests:

```sh
npm test
```

Run the real-browser integration tests (use local fixtures, not live matches):

```sh
npm ci
npx playwright install chromium
npm run test:browser
```

The browser tests load the unpacked extension into a temporary Chromium profile and delete that profile afterward. They check both JavaScript worlds, UI behavior, and exports. Screenshots are in `test-results/inspector.png` and `test-results/inspector-mobile.png`. They also check all eight languages, automatic locale changes, manual overrides, successful image loading, and broken-image fallback. Hover tests cover native player/card association, duplicate names, identical dream appearances, reordered cards, pinning, keyboard access, live updates, stale data, click passthrough, room cleanup, and narrow-screen positioning. Hover screenshots are saved alongside the panel screenshots. Matchup checks cover teams, MP changes, reusable miracles, ambiguous ownership, translated names, pinned updates, and mobile layout; screenshots use the `matchups-` prefix. Native visibility fixtures verify direct dream artwork/stats, original snapshot preservation, item clicks, fog transitions, status updates, target availability, image fallback, and unsupported view layouts. Their screenshots use the `native-visibility` prefix.

Name-label fixtures verify rule editing, live native badges, saved settings, and landscape layout. Probability fixtures check counting, pool selection, Bayesian controls, translated search, export, icon-tab keyboard navigation, item artwork, collection while closed, and portrait/landscape layout; screenshots use the `probability-dashboard` prefix.

Run the same browser checks against the generated userscript, or run the extension and userscript suites in sequence:

```sh
npm run test:browser:userscript
npm run test:browser:all
```

The userscript checks inject the generated file into the page before the fixture's first script runs. They verify the payload's page-context behavior; they do not install Tampermonkey or validate its permissions and injection settings. Userscript screenshots are in `test-results/inspector-userscript.png` and `test-results/inspector-mobile-userscript.png`.

After changing shared files in `extension/`, regenerate the committed userscript with Python 3:

```sh
npm run build:userscript
npm run check:userscript
```

The check fails if `userscript/godfield-room-inspector.user.js` differs from the generated output. Edit the shared sources rather than the generated file.

Create an installable ZIP and userscript with Python 3:

```sh
npm run package
```

The ZIP contains only extension files; `dist/godfield-room-inspector.user.js` is the standalone userscript. Tests and research notes remain in the repository. The catalogs are sourced from God Field's public localization files and retain their original one-based ordering. To refresh, download all eight `/i18n/<language>.json` files into a directory, then run `python3 scripts/build-catalog.py /path/to/catalogs`. The generator checks that item counts and image/category identities align across languages before writing `extension/catalog.js`. Review changes against the current client before replacing it.

## Project files

The [randomness and seed-recovery investigation](docs/randomness.md) documents the published gift weights, controlled Training experiments, and a bounded timestamp-seed search. No seed or next-result predictor has been established. Its offline checks run with `python3 tests/randomness_audit_test.py`; the separate live probe requires explicit command-line opt-in.

- `extension/`: unpacked browser extension.
- `userscript/`: generated, installable Tampermonkey userscript.
- `tests/`: unit tests and offline sprite fixtures.
- `scripts/`: browser checks, catalog/userscript generation, and release packaging.
- `docs/`: investigation notes and a curated preview.

Generated ZIPs, test screenshots, browser profiles, and local captures are excluded from Git. Manually reviewed, sanitized randomness-research observations are retained under `docs/research/`.

## Attribution

This is an unofficial project. Item data, translations, and artwork originate from God Field; see [third-party notices](THIRD_PARTY_NOTICES.md).
