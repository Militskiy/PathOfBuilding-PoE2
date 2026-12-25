# Native GGG integration

## What the player sees

**Upgrade Check → Add character → Sign in with Path of Exile** starts account linking. GGG handles authorization. The assistant receives the callback, lists PoE2 characters and lets the player choose one by name, league, class and level. Preview the first complete build before saving.

After linking, **Sync character** refreshes the selected build in one action while authorization is valid. Show the last successful snapshot, any unresolved conflicts and one Undo action. If consent has expired, explain why reauthorization is needed. A saved build stays usable offline.

Rust handles authorization, HTTP, token lifecycle, roster, validation, persistence and errors. The local Lua engine handles import and calculations. Remove the dependency on PoB2 Desktop, shared download files, watching a second application, clipboard codes, browser profile pages and manual XML saves. No account credentials go through Lua.

## Access and consent

Check [GGG's developer guidelines](https://www.pathofexile.com/developer/docs), [authorization guide](https://www.pathofexile.com/developer/docs/authorization) and [API reference](https://www.pathofexile.com/developer/docs/reference) before implementation and again before release. Record the date, supported resources and required scopes. The last review found new applications paused and one product allowed per registration.

Use a public desktop client authorized to cover this product. A fork's license and GitHub ancestry alone do not establish that coverage. Keep the upstream OAuth entry point out of the new application. Never copy a different product's client identity, settings, cookies or tokens. Inspect the fork's `src/Classes/PoEAPI.lua` and `src/Classes/ImportTab.lua` for response formats and import behavior.

If authorized configuration is absent, implement the complete Rust flow with a local mock transport and synthetic responses. Show a clear unavailable state for live linking. Keep tests and demo accounts separate from real accounts. Continue the other milestones. Mark the live test blocked until authorization is available. Never invent credentials or describe a fixture as server data.

1. Request only `account:characters` for roster and character reads. Register the application identifier, contact and permitted loopback callback. Send GGG's required identifying User-Agent. No client secret belongs in a desktop build.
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

Reviewed the [guidelines](https://www.pathofexile.com/developer/docs#guidelines), [authorization](https://www.pathofexile.com/developer/docs/authorization) and [character reference](https://www.pathofexile.com/developer/docs/reference#characters-list). This interface continues the existing PoB2 fork under the project owner's direction. The default public metadata uses `pob`, the fork's registered localhost redirects on 49082–49084, only `account:characters` and an identifying User-Agent with the fork's own issue tracker. GGG describes the warning for unverifiable public clients. Confirm product coverage with the registration holder before distribution. The public documentation does not independently confirm coverage for every derivative. No live authorization or private character requests were made during development.

Access and refresh tokens exist only for the current process. The application stores a one-way subject identifier and hashed character ID to prevent accidental relinking across accounts. Only the roster and selected character use the authenticated API. The calculator receives validated build fields, with account, listing and token fields excluded. A file named `registration.json` in the chosen home containing `null` explicitly disables linking. Invalid overrides also disable it. Only a public registration with approved loopback host, path and ports belongs there. Never supply a client secret or token.

The in-app sign-in action opens the system browser. Closing or cancelling the pending dialog cancels the callback. Sessions never cross processes, so the console defaults to local summaries. An explicit `account-session --authorize` lists the roster for that invocation. Signed-in desktop users can sync an existing link in one step. A 401 or grant failure requires fresh consent. If a level, class, account, character, league or game mechanic cannot be verified, the previous saved build remains available. Re-select a changed ascendancy through a fresh roster preview. Review conflicts between manual reports and the snapshot separately.
