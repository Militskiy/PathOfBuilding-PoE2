# Character sync in the PoB2 fork

The redesign brings PoB2's existing character workflow into the fork's Rust interface. Start with `src/Classes/PoEAPI.lua` for the roster and character responses and `src/Classes/ImportTab.lua` for build import. Preserve the Lua importer and the way PoB2 reads and saves builds.

## What the player sees

**Account → Sign in with Path of Exile** starts account linking. GGG handles authorization. PoE2 Optimizer receives the callback, lists PoE2 characters and lets the player choose one by name, league, class and level. Preview the first complete build before saving.

Open **Account** with **Alt+9**, even before choosing a league. Use **Load characters** for a remembered login. Select a saved character for the current league or preview and save a roster entry. **Sync character** refreshes the selected build in one action while authorization is valid. Show the last successful snapshot, any unresolved conflicts and one Undo action. If consent has expired, explain why reauthorization is needed. A saved build stays usable offline.

Rust handles authorization, HTTP, token lifecycle, roster selection, validation, persistence and errors. Pass the validated character directly to the fork's Lua importer for calculations. Complete this workflow in one installation without shared download files, window monitoring, pasted codes or manual XML saves. Keep account credentials out of Lua.

### Sync on launch

Select a saved character in **Account** and turn on **Sync last character on launch**. The setting is off by default and belongs to the current data folder. Enabling it targets the displayed character. Selecting, saving, manually syncing or restoring a character sets the next target by name and league. Browsing the roster, previewing a build or changing the Quick Loot league leaves the target alone.

At launch the desktop checks the saved selection once. A linked character with a matching saved login can renew that login and request the character directly. This step never opens a browser or downloads the roster. A signed-out profile, a local build or the Practice sample skips the request. Quick Loot stays usable while the check runs. Open Account to see the result or cancel the pending update.

The normal import and Undo checks apply. The save transaction also verifies that sync is still enabled and the same character is still selected. A failed or cancelled update keeps the existing snapshot and Undo point. Sign in again if required and use **Sync character** to retry.

## Native sign-in

Use the [OAuth protocol reference](https://www.pathofexile.com/developer/docs/authorization) for the sign-in flow and the [character API reference](https://www.pathofexile.com/developer/docs/reference#characters-list) for response fields. Test the mapping against the PoB2 revision bundled with the fork.

Use the public OAuth client configuration authorized for this fork. Keep the player in control of sign-in. Never import another installation's credentials, cookies, settings or tokens.

If client configuration is missing, test the full flow with local synthetic responses. Keep saved builds usable offline, show that live linking is unavailable and continue the other milestones. Record fixture results separately from live verification.

1. Request only `account:characters` for roster and character reads. Load the client identifier, contact and loopback callback from configuration. Send an identifying User-Agent. Keep client secrets out of the desktop build.
2. On the player's sign-in action, use authorization code with S256 PKCE, a fresh cryptographically random verifier and state, and a short-lived listener bound to loopback. Use a maintained OAuth library. Check the exact callback host, path, state and single-use code. Close on success, error, cancellation or timeout. Redact URLs containing secrets.
3. Use trusted OS authorization or the system browser for GGG consent as described in [RFC 8252](https://www.rfc-editor.org/rfc/rfc8252.html#section-4.1). Return directly to the app. No embedded password form, copied authorization code or background login. If no external consent surface is allowed, stay offline until an approved OS flow exists.
4. Send tokens only to the intended official HTTPS endpoint. Enforce timeouts, response size limits, redirect restrictions and scope checks. Respect rate-limit headers and `Retry-After`. Deduplicate concurrent refreshes. Handle denied consent, 401, 403, 429, network loss and malformed responses without retry loops.
5. Keep access tokens in memory. If persistent sign-in is enabled and authorized, use Windows credential storage for renewable tokens, rotate them on refresh, scope them to the selected account and clear them on sign-out. No secrets in logs, SQLite, crash dumps, URLs shown to the player, command arguments, screenshots, telemetry or release files.

## The full sync transaction

- Read the [PoE2 roster](https://www.pathofexile.com/developer/docs/reference#characters-list) with `GET /character/poe2` at `https://api.pathofexile.com`. The roster is metadata. A higher roster level alone cannot update a simulated build.
- Fetch the [selected character](https://www.pathofexile.com/developer/docs/reference#characters-get) using `GET /character/poe2/{encoded-name}`. Encode the name as one path segment. Validate the response envelope, pinned account and character identity, name, realm, league, class, level and required collections. Handle an absent character, deleted identity, league transfer or level regression without replacing a save.
- Pass the validated inner character to a disposable copy of the active build. Apply `ImportPassiveTreeAndJewels` and `ImportItemsAndSkills` from that same response. Import level, attributes, equipment, weapons and alternate sets, skills and supports, jewels, ordinary and weapon-set passives, quest allocations and other supported configuration. Protect inactive sets and manual plans. Restore the selected skill when valid.
- Check imported equipment by slot and identity, missing and retained items, jewels, gem groups and levels, passives, skill, weapon set and calculated output. Test XML save and reload. An empty but valid collection differs from an absent or malformed one. Flag unsupported mechanics explicitly. Preserve the prior build on an incomplete import.
- Recheck the selected account, character and saved revision before committing. Save one snapshot, one undo point and the successful timestamp atomically. Duplicate content preserves the undo point. Keep manual reports and flag conflicts. Re-run the open comparison on the original saved drops, with the new revision. A stale background response cannot switch the selected character.
- Treat the result as a server snapshot. GGG's [character schema](https://www.pathofexile.com/developer/docs/reference) marks loose inventory as PoE1-only. Keep PoE2 stash contents, wallets and purchases separate and player-supplied.

## Market access

Use the [public Currency Exchange](https://www.pathofexile.com/developer/docs/reference) for completed hourly PoE2 transactions. Select the requested league and record actual observation times. Use supported economy providers for estimates, respecting their [published cache and distribution guidance](https://poe.ninja/docs/api). Never send build data or credentials to pricing services.

At the last review the public GGG reference provided no general PoE2 equipment listing search feed. Keep search generation native. Produce verified-format, uncapped Instant Buyout links in the correct league. Opening one is an optional player action. Keep the core workflow in the app. Use supplied or reviewed observations until a documented source grants listing access. No scraping, hidden endpoints, overlay automation, automatic messages or purchases. A matching search URL alone establishes no stock or price.

## Fork implementation check · 2026-12-25

Reviewed the [guidelines](https://www.pathofexile.com/developer/docs#guidelines), [authorization](https://www.pathofexile.com/developer/docs/authorization) and [character reference](https://www.pathofexile.com/developer/docs/reference#characters-list). This interface continues the existing PoB2 fork under the project owner's direction. The default public metadata uses `pob`, the fork's registered localhost redirects on 49082–49084, only `account:characters` and an identifying User-Agent with the fork's own issue tracker. GGG describes the warning for unverifiable public clients. Confirm product coverage with the registration holder before distribution. The public documentation does not independently confirm coverage for every derivative. The original 0.1.0 development tests used synthetic responses. The owner later authorized a read-only diagnostic on their saved session. See the [implementation log](PROGRESS.md) for the result. Crafting and release checks use isolated profiles.

In 0.1.0 access and refresh tokens existed only for the current process. The application stores a one-way subject identifier and hashed character ID to prevent accidental relinking across accounts. Only the roster and selected character use the authenticated API. The calculator receives validated build fields, with account, listing and token fields excluded. A file named `registration.json` in the chosen home containing `null` explicitly disables linking. Invalid overrides also disable it. Only a public registration with approved loopback host, path and ports belongs there. Never supply a client secret or token.

The in-app sign-in action opens the system browser. Choose **Cancel** or leave Account to stop a pending sign-in. The console defaults to local summaries. Its browser sign-in uses an isolated in-memory session. An explicit `account-session --authorize` lists the roster for that invocation. Signed-in desktop users can sync an existing link in one step. A 401 or grant failure requires fresh consent. If a level, class, account, character, league or game mechanic cannot be verified, the previous saved build remains available. Re-select a changed ascendancy through a fresh roster preview. Review conflicts between manual reports and the snapshot separately.

## Import limits and release checks

The [PoE2 character schema](https://www.pathofexile.com/developer/docs/reference#type-Character) includes an optional `squire` collection. The pinned PoB2 importer has no destination for that equipment. An absent or empty array is supported. A populated array raises an explicit warning and cancels the import. Invalid types are refused. The current pack also omits the extra Impale extraction effect from Maligaro's Perfection. The preview and comparison warn about it.

The [portable checks](DELIVERY.md#clean-install-and-upgrade-tests) combine a synthetic authorization and refresh with the actual packaged Lua worker. They select one roster member, save a validated preview, compare a saved ring in both positions, add unrelated loot and press **Sync character** once after a same-level equipment change. They check the original candidate IDs, refusal of unsupported equipment, byte-for-byte preservation of the database on failure, Undo and sign-out. Restarts cover an opt-in refresh, a different login, cancellation and another window changing the target. This does not establish whether the live service will authorize a specific account or whether a future game patch will import correctly.

## Desktop sign-in and preview in 0.1.1

The switch to PoE2 Optimizer preserves the `PoE2 Assistant/GGG/` credential prefix and the profile-based lookup. Keep the same data home and Windows user when following the [first upgrade](DELIVERY.md#first-upgrade-from-poe2-assistant). Never export or rename a credential.

Authorize once after upgrading from 0.1.0. Windows Credential Manager holds a generic credential for the current Windows user, app profile, public client, callback configuration and scope on this PC. Its contents are the renewable token, the account hash and the validated loopback address. Each new process starts without an access token. Loading the roster or choosing Sync character can renew the login. Starting with 0.1.5, the optional launch sync can also renew it. Local previews and CLI commands leave the saved desktop login alone. Sign out removes the record. The app never reads another PoB installation.

An expired grant, invalid scope or changed subject ends the login. A transient connection failure preserves it for a later retry. The two empty profile locks serialize renewal and changes to the Windows credential. Each write checks the previously observed credential so another window cannot restore a stale grant. The UI warns when Windows storage is unavailable or GGG does not issue a renewal. No file fallback exists.

[GGG authorization](https://www.pathofexile.com/developer/docs/authorization) describes a short public-client refresh lifetime, single-use rotation and an expiry that does not extend. Its general token storage guidance also calls for server-side protection of refresh tokens. This private Windows fork uses the local OS vault under the requested desktop design. Confirm the registration holder’s native storage arrangements with GGG before distribution.

The [GGG character and item reference](https://www.pathofexile.com/developer/docs/reference#type-Character) marks quest stats optional and the numeric item frame deprecated. An omitted list produces a review warning. If a previously imported boss reward would be lost, sync stops. Explicit empty lists still remove old imported rewards. The numeric field is supplied to older PoB2 packs from a recognized standard frame ID or rarity. Ambiguous values fail validation. Active-tree verification accepts the exact saved ascendancy internal ID as well as display names. An implicit skill without a level must match a grant or default attack in the signed calculator. Error messages use fixed field names and one-based positions without private response values.

Run the additional Windows storage gate from the repository root with `cargo test --manifest-path assistant/Cargo.toml --locked --offline --lib disposable_windows_login -- --ignored`. It uses a fresh temporary profile, a synthetic registration and no network. The test removes its own credential.

## Equipment and skill verification in 0.1.2

The [GGG Item and ItemSocket schema](https://www.pathofexile.com/developer/docs/reference#type-Item) makes socket positions and lists optional. The picker preserves the response order of non-jewel inserts, including repeated rune names. When there are more inserts than slots it adds just enough occupied rune slots to the disposable input. It never infers an empty slot. An invalid, duplicate or ambiguous position is refused. Jewels still need exact positions. The imported item and the reloaded XML must each include every expected rune.

The bundled calculator permits a weapon-only ascendancy passive only if the tree tags it for a weapon set and it belongs to the selected ascendancy. The active weapon set follows the main skill on first import. Sync retains the prior choice. PoB2 derives default attack levels from the equipped weapon and character. The engine can also derive a skill level from a specific equipped item or allocated passive. The verifier checks the granting source on reload and warns when the reported level differs. A missing or changed ordinary gem, support or quality still stops the import.

If PoB2 drops passive allocations, the picker shows read-only equipment and skill names directly from GGG with a missing count. The partial result has no XML or calculated totals and cannot replace a saved snapshot. Check for an unallocated or reset tree in game and verify the installed calculator before trying again.

For an explicitly requested diagnostic, run `poe2-optimizer.exe account-session --check-previews 3`. This is the one console mode that uses the saved desktop sign-in. It can renew the grant, fetches the roster and previews the first one to five characters in memory. It reports positions, elapsed time and fixed error categories only. No build is saved. Close other windows first so they don't retain an obsolete grant. Ordinary offline checks and automated tests never invoke this mode.
