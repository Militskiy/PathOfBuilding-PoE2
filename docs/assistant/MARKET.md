# Prices, coverage and trade links

Quick Loot reads saved evidence for the selected league. You can compare the original observations with estimated values and see the clock for each. A price check never records a purchase. Estimates, completed trades, reviewed asks, craft costs and wallet balances have different meanings.

## First use

1. Use **Get data** on Crafting Bases to index the [RePoE public game data](https://repoe-fork.github.io/poe2/). This explicit download checks the data version before and after transfer. An existing catalog stays usable if indexing fails. A local index also works offline. Source files and generated databases stay local. If an incompatible file already occupies the default catalog path, the replacement uses catalog.recovered.sqlite3 and preserves the other file.
2. Select a league. Market Cache shows what is known, missing or stale. **Refresh** requests the previous completed hour from the [GGG Currency Exchange](https://www.pathofexile.com/developer/docs/reference). Up to three earlier digests can supply missing prices. Each retains its actual hour. The other category feeds need an operator cache or a dated snapshot.
3. On Currency Exchange, select a row and enter both quotes in Ex per unit. For a quantity, use Ex divided by quantity, for example `660/2`. Buy means Ex paid and sell means Ex received. At 330 and 320 the midpoint is 325. Reset to automatic at any time. Overrides expire at 24 hours. Historical ratio extremes are never buy and sell inputs.
4. Type a name or class into the list. Unique ranks refer to the unfiltered list. An identity includes name, base, variant, corruption and league. On Crafting Bases the default search is for one exact item level, starting at the higher of 60 and the drop level. The broader search removes the upper bound. Quality and empty sockets are minimums. A missing price is unknown.
5. Opening a validated Instant Buyout URL is optional. Only player-reviewed results establish a dated sample. Use the exact matching URL and key. The 15-minute review threshold is distinct from the 24-hour limit for old ballparks. Neither a link nor an estimate establishes availability.

Direct Ex conversion uses volume traded in the completed hour. Indirect pairs use a Divine or Chaos bridge in that same hour, choosing the larger eligible traded quantity. A current manual override takes precedence, then GGG trades, the Currency overview, other exchange estimates, a consistent unique overview rate and finally POE2 Scout. The freshest observation within a tier wins. Ex is the unit. A mixed-currency reviewed sample uses the most sampled convertible band for sorting. An original amount remains visible even when the Ex rate is missing. A manually imported exchange subset updates only its included currencies. The active conversion and historical observed equivalent are separate JSON fields. Rates never change a wallet or its separate spending assumptions.

## Refresh and privacy

A successful explicit online refresh enables the first eligible recorded check on a new local day to refresh that league in the background. The current report appears first. A fully saved batch can update by ID without reading the clipboard again. A mixed batch with currency stacks keeps its original rows and timestamps for the session. Concurrent callers share a database claim. A failed daily attempt can be retried explicitly. Startup, preview, offline, private, read-only and no-prices checks start no refresh. Importing a snapshot never enables daily requests. There is no service or scheduled task.

A category can fail independently. The last success and dated values remain visible. A validated HTTP 304 can renew unchanged covered estimates. Exchange hours keep their original timestamps. Rate-limit pauses apply across leagues for that provider. No requests contain builds, seller names, characters or credentials. Public clients use separate HTTPS connections from authentication with a fork identifier, bounded responses, no redirects and no automatic retries.

## Economy estimates

The [poe.ninja API guidance](https://poe.ninja/docs/api) asks desktop clients to use their own caching infrastructure. No public backend is deployed or assumed here. Without a relay, public GGG exchange is still available and the other categories show partial coverage. For an operator-managed deployment place `market-relay.json` in the selected home, using the operator's actual HTTPS origin. Map league display names to provider league IDs only where necessary.

```json
{"origin":"https://economy.example.org","leagues":{"Training Ground":"Training Ground"}}
```

The operator should allow only these GET routes, valid league IDs and the type names in `assistant/src/market/http.rs`. It must coalesce requests across clients, identify its application and contact to the upstream, respect caching directives, propagate validators and rate-limit responses, and return the upstream JSON schema. The client sends the encoded league and type.

- `/poe2/api/economy/stash/current/item/overview` covers eight unique groups.
- `/poe2/api/economy/exchange/current/overview` covers fifteen currency and material groups.

For offline use, see [the synthetic envelope](../../assistant/fixtures/market.json). Use an ISO 8601 observation time with offset, matching league and any supported subset of categories. An optional `hour` field takes a complete GGG digest with a completed `next_change_id`. Import atomically with `market-refresh --league LEAGUE --snapshot FILE`. Supply real observation dates for real data. The example is intentionally historical.

`rates-refresh` is separate and explicit. It uses [POE2 Scout](https://api.poe2scout.com/openapi/v1.json) reference prices for Divine, Exalted and Chaos Orbs, checks the three IDs and caches one complete snapshot per league for 15 minutes. `--offline` reuses it with its original date and warning when old. `rates DIGEST` only reads direct completed pairs for the chosen unit.
