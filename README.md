# PoE2 Optimizer

PoE2 Optimizer is an independent fork of [Path of Building 2 Community](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2). Its Windows x64 interface starts with two questions players ask when loot drops.

- **What should I keep or sell?** Quick Loot shows estimated values for your league and links to Instant Buyout searches.
- **Is it an upgrade?** Upgrade Check uses PoB2's calculations to compare a drop with your equipped gear and show the effects on damage and defenses.

[Build and verify the portable Windows app](docs/assistant/DELIVERY.md) from this fork. Extract all six files from `PoE2-Optimizer-0.1.5-windows-x64.zip` together and launch `poe2-optimizer.exe`. This is a private development build. No fork release is published here.

**Already using PoE2 Assistant?** Follow the [one-time upgrade](docs/assistant/DELIVERY.md#first-upgrade-from-poe2-assistant) to keep your builds and saved login. Later releases use **Check for updates**. The Rust desktop includes LuaJIT and loads PoB2's calculations and character importer from an independently signed calculator pack.

Try the [native crafting planner](docs/assistant/CRAFTING.md) with **Alt+8**. Import item JSON, select your targets, compare per-use odds, and rehearse a route offline. The [desktop guide](docs/assistant/README.md) links to the [command inventory](docs/assistant/PARITY.md), [planning tools](docs/assistant/PLANNING.md), [opt-in migration](docs/assistant/MIGRATION.md) and [verified results](docs/assistant/PROGRESS.md).

Try the [offline sample and gear checks](docs/assistant/BUILD.md#character-and-gear-checks) from a local build. Use **Account** (**Alt+9**) for Path of Exile sign-in, character selection, sync and Undo. Enable **Sync last character on launch** there to refresh your selected linked character when you open the app. [Account notes](docs/assistant/GGG.md) describe the public-client warning, read-only scope and synthetic verification. See [market setup](docs/assistant/MARKET.md) to check trade links, catalog coverage and saved prices offline.

For development, start on `main` in the `PoE2-optimizer` Git root. See [parallel worktrees and upstream sync](docs/assistant/DEVELOPMENT.md).

This product isn't affiliated with or endorsed by Grinding Gear Games in any way.

---

## Path of Building 2 Community

The screenshots, features and downloads below describe the original [community project](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2).

<p float="middle">
  <img alt="Tree tab" src="https://github.com/user-attachments/assets/225bf25f-1ac4-4639-b280-565a24d2a2fc" width="48%" />
  <img alt="Items tab" src="https://github.com/user-attachments/assets/de8e6dc0-1e1a-46c5-b8a4-18877e67d48d" width="48%" />
</p>

### Download PoB2 Community
Head over to the [Releases](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/releases) page to download the install wizard or portable zip.

### Features
* Comprehensive offence + defence calculations:
  * Calculate your skill DPS, damage over time, life/mana/ES totals and much more!
  * Can factor in auras, buffs, charges, curses, monster resistances and more, to estimate your effective DPS
  * Also calculates life/mana reservations
  * Shows a summary of character stats in the side bar, as well as a detailed calculations breakdown tab which can show you how the stats were derived
  * Supports all skills and support gems, and most passives and item modifiers
    * Throughout the program, supported modifiers will show in blue and unsupported ones in red
  * Full support for minions
  * Support for party play and support builds
* Passive skill tree planner:
  * Support for jewels including most radius/conversion and timeless jewels
  * Features alternate path tracing (mouse over a sequence of nodes while holding shift, then click to allocate them all)
  * Fully integrated with the offence/defence calculations; see exactly how each node will affect your character!
  * Can import PathOfExile.com and PoEPlanner.com passive tree links; links shortened with PoEURL.com also work
* Skill planner:
  * Add any number of main or supporting skills to your build
  * Supporting skills (auras, curses, buffs) can be toggled on and off
  * Automatically applies Socketed Gem modifiers from the item a skill is socketed into
  * Automatically applies support gems granted by items
* Item planner:
  * Add items from in game by copying and pasting them straight into the program!
  * Automatically adds quality to non-corrupted items
  * Search the trade site for the most impactful items
  * Fully integrated with the offence/defence calculations; see exactly how much of an upgrade a given item is!
  * Contains a searchable database of all uniques that are currently in game (and some that aren't yet!)
    * You can choose the modifier rolls when you add a unique to your build
    * Includes all league-specific items and legacy variants
  * Features an item crafting system:
    * You can select from any of the game's base item types
    * You can select prefix/suffix modifiers from lists
    * Custom modifiers can be added, with Master and Essence modifiers available
  * Also contains a database of rare item templates:
    * Allows you to create rare items for your build to approximate the gear you will be using
    * Choose which modifiers appear on each item, and the rolls for each modifier, to suit your needs
    * Has templates that should cover the majority of builds
* Other features:
  * You can import passive tree, items, and skills from existing characters
  * Share builds with other users by generating a share code
  * Automatic updating; most updates will only take a couple of seconds to apply

### Changelog
You can find the full version history [here](CHANGELOG.md).

### Contribute
You can find instructions on how to contribute code and bug reports [here](CONTRIBUTING.md).

### Licence
[MIT](https://opensource.org/licenses/MIT)

For 3rd-party licences, see [LICENSE](LICENSE.md).
The licencing information is considered to be part of the documentation.
