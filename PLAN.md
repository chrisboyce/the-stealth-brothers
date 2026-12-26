# PLAN: The Stealth Brothers (TSB)

A co-op vehicle FPS for Steam Deck.

Handoff for the Claude Code session. Work through the milestones in order. Do not start gameplay until M1, M2 and M3 pass on real hardware.

**Names:** show "The Stealth Brothers" to players (window title, menus, Steam shortcut). Use `tsb` for paths, crates, binaries and the network protocol. The repo is `the-stealth-brothers`.

## 1. What we are building

- First-person, fast-paced combat with vehicles.
- One person can play alone. The other can join a game already in progress.
- Built for two friends on Steam Decks. No matchmaking and no public lobbies.
- Two players is an expectation, not a rule. Store players in a list, identify them by ID, and never assume "the other player". Test and tune with two only; do not build UI or features for more.
- The Steam Deck is the only target. The X230 laptop is a temporary test machine and must never limit the design.
- Added to Steam as a non-Steam game and launched from Gaming Mode.
- Updates itself. After the first install, nobody should need Desktop Mode.

- Co-op against AI enemies (PvE). Not a PvP game. Friendly fire is an optional host setting, off by default.

**The second player is not technical.** They must never type or paste an address, key or code, and never need a terminal. For them, joining is: open the game, press **Join**.

## 2. Hard rules

1. **Version control is jj.** Never run a `git` command. `jj git push` and `jj git fetch` are jj commands and are fine. The `.git` directory beside `.jj` is storage that Nix and GitHub need; leave it alone.
2. **No keys or addresses in source.** That covers private keys, device IDs, IP addresses and setup bundles, in code, tests, fixtures, docs and commit messages. Generate them at runtime or read them from outside the repo.
3. **All tooling comes from the flake.** No "install this first" steps, apart from podman being enabled on the host.
4. **Every published build comes from a pushed revision.**
5. Source and binaries may be public.

## 3. Decisions

| Area | Decision |
|---|---|
| Engine | Bevy 0.20, pinned |
| Physics | avian3d 0.8 |
| Transport | iroh 1.7 through `aeronet_iroh` 0.22 |
| Replication | `bevy_replicon` 0.45 with `aeronet_replicon` 0.22 |
| Authority | Host owns the world; each player owns what they control |
| Deck build | Start with Valve's sniper SDK container, run by a flake app; confirm in M0 |
| Hosting | GitHub Releases on the public repo |
| Server | None for now |

These crate versions were checked together on 2026-12-26: Cargo resolves them to a single Bevy (0.20.1) and a single iroh (1.7.0). They have **not** been compiled together yet; that is part of M0. Bevy 0.20.1 needs Rust 1.97.1 or newer.

If the container turns out to be painful, `cargo-zigbuild` targeting glibc 2.31 is the fallback. Either way, the binary checks in section 6 decide.

Do not upgrade Bevy casually. Every crate in the table has to move with it.

## 4. Prior art: the-bluesmobile

Reference: https://github.com/chrisboyce/the-bluesmobile

This was an unreleased experiment. **Treat it as suggestive, not prescriptive.** Do not copy its code or structure by default, and do not keep something because it was done that way there. Where it disagrees with this plan, follow the plan. Where the plan is silent, choose what suits this game.

**Ideas worth a look**
- Building inside Valve's sniper SDK container. A static check of its v0.1.6 binary found the standard Linux loader, glibc 2.30 at most and no `/nix/store` paths. That is encouraging, but only M0 proves it for this game.
- An in-process network pair for tests, and a way to run two copies on one machine.
- Keeping the updater out of dev builds with a feature flag.

**Pitfalls to avoid, whatever the design**
- Unpinned build images or toolchains, and build steps that hide failures.
- `gh release` uploads written as `file#name`: that sets a label, not the filename.
- One short timeout covering a whole download. Use a connect timeout plus a stall timeout.
- Updating a lone binary when the game also needs libraries or assets. Ship one archive.
- Sending movement over a reliable, ordered stream, where one lost packet delays everything after it.
- A new network identity on every launch.
- Publishing builds from code that was never pushed.

## 5. Networking

### Sessions

- **Solo play is a hosted game with nobody else in it.** There is one code path. Never write a separate offline mode.
- The host's Deck runs the world and keeps the save.
- The main menu quietly checks whether anyone in `peers.toml` is playing. If so, the top button becomes **Join <name>**. If not, it is **Play**.
- If both started separately, offer **Join <name>** in the pause menu too. Joining saves your own game first.
- Joining mid-game sends a full snapshot, then live updates.
- Guests connect only to the host, which passes on what other guests need. A `MAX_PLAYERS` constant, set to 2, limits joins.
- When a guest leaves, the host keeps playing. When the host leaves, the session ends for the guests. No host migration.
- Pausing works only while alone.

### Authority

| Thing | Who decides |
|---|---|
| Your own movement, camera and aim | You |
| A vehicle | Its driver; the host when empty |
| Whether your shot hit | You, the shooter |
| Enemies, health, pickups, spawns, score, friendly-fire setting | The host |

This keeps controls instant without prediction and rollback. It works because the players trust each other. Remote objects are drawn slightly in the past and interpolated.

**Known compromises**
- With friendly fire on, a teammate can hit you just after you reach cover. Acceptable for co-op. With it off, the host ignores player-on-player damage.
- When two player-driven vehicles collide, each Deck sees a slightly different bump. The host decides the damage.
- A gunner is attached locally to the driver's interpolated vehicle. Test this early, because it is the likeliest source of jitter.

### Messages

- Unreliable: player and vehicle state, 30 times a second, latest wins.
- Reliable: shots that hit, damage, enter/exit vehicle, spawns, joins.
- Put the protocol version in the ALPN, such as `tsb/3`. On mismatch, show "Update needed".

### Identity: pre-loaded, never typed

Each device has a permanent iroh key, so its ID never changes, even when its IP address does. Chris creates everything once on `fun-time` with `nix run .#provision`:

1. Generate a key for each device: Chris's Deck, the friend's Deck, the laptop and the `fun-time` bot.
2. Write one setup bundle per device, containing the installer, that device's own `identity.key`, and a `peers.toml` listing the names and IDs of the others.
3. Save the bundles outside the repo, in `~/.config/tsb/provision/`. The command must refuse to write inside the repo.

Rules:
- A bundle contains a private key. Hand it over in person or send it privately. **Never attach one to a GitHub release.**
- Updates never touch `identity.key` or `peers.toml`.
- The host accepts only IDs in `peers.toml`.
- Never use the same key on two devices.
- If a Deck is lost or replaced, provision again and replace the other devices' `peers.toml`.

By default, iroh publishes only the relay URL to its lookup service, not IP addresses. Keep that default.

A one-time pairing code could replace this later, but do not build it now.

### First install on the friend's Deck

This is the only Desktop Mode step. Chris has the second Deck, so he can do this before handing it over.

- The bundle has one double-clickable installer. It copies the files, installs the keys and adds the game to Steam.
- SteamOS may provide `steamos-add-to-steam` for that last part; verify it on the Deck. Otherwise, document the manual "Add a Non-Steam Game" step with screenshots.
- Running it twice must be safe and must keep existing saves.

### No Steam invites

The Join button does the same job. Steamworks would add a bundled library and rely on a borrowed demo app ID.

### If the free relays are not good enough

Measure first (M2). If direct connections fail and relayed play feels bad, run `iroh-relay` on a $5 VPS with a DNS name. Load the relay URL from config, never from source.

## 6. Updates

### On disk

```
~/.local/share/tsb/
  launcher              # what Steam points at; never moves
  versions/<build>/     # binary, libs, assets
  current -> versions/<build>
  previous -> versions/<build>
  state.json            # failed-start counter
  identity.key          # 0600
  peers.toml            # friend's name and ID
```

### Launcher

A small static musl binary with no networking.

1. Read `current` and the failed-start counter.
2. After two failed starts, switch back to `previous` and mark the bad build so it is not offered again.
3. Increment the counter, then `exec` the game, so it stays the process Steam launched.

The game resets the counter after 10 seconds at the menu.

### Updater, inside the game

1. In the background, fetch `manifest.json` and its signature from a configurable base URL.
2. Verify the Ed25519 signature before parsing anything.
3. If the build number is higher, download the archive and check its size and SHA-256.
4. Unpack to a temporary directory on the same filesystem, rename it into `versions/`, then swap the symlinks atomically.
5. Show **Restart to update**, which re-execs the launcher. Never interrupt a session.

Any failure leaves the installed version untouched and playable.

The manifest contains: build number, display version, protocol version, source revision, archive name, size and SHA-256.

### Release: `nix run .#release`

Stop at the first failure:

1. The working-copy change is empty and its parent is pushed to `main`.
2. Tests and the secret scan pass.
3. Build for the Deck.
4. Confirm the archive contains no `identity.key` or `peers.toml`. Inspect the binary: standard loader, no `/nix/store`, glibc 2.31 or lower, and every non-system library is in the archive.
5. Sign the manifest with a private key kept outside the repo.
6. Create a **draft** GitHub release targeting the exact revision, upload everything, then publish, so players never see a partial release.

The verification key is public by nature and has to be in the binary. To keep it out of source, inject it at build time and fail the build if it is missing.

**Back up the signing key.** Losing it means both Decks need a manual reinstall.

## 7. Machines and deployment

| Machine | Role |
|---|---|
| `fun-time` | Headless workstation. Holds the repo and does all editing, builds, tests, bots, provisioning and releases |
| `x230-laptop` | The screen in front of Chris. Runs builds as the second player until the other Deck turns up |
| Steam Deck | The real target |

### SSH access (already set up by Chris)

| From | To | Command |
|---|---|---|
| `fun-time` | Deck | `ssh steam-deck` |
| `x230-laptop` | Deck | `ssh steam-deck` |
| `x230-laptop` | `fun-time` | `ssh fun-time`, using the key already unlocked in the SSH agent |

- Use only these names. Addresses live in `~/.ssh/config` on each machine and never go in the repo.
- Use `ssh -o BatchMode=yes` in scripts, so a problem fails instead of waiting for a prompt.
- If the agent has no key, ask Chris to run `ssh-add`. Never ask for, read or store a passphrase.
- If the Deck does not answer, it is probably asleep. Ask Chris to wake it.
- On the Deck, change only this game's own files unless Chris agrees.

### Two Claude Code sessions, one repo

- **Only the `fun-time` session edits code or uses jj.** This avoids conflicting changes.
- The `x230-laptop` session fetches builds, runs them, and reports logs and screenshots.

### Laptop: `play`

The laptop pulls builds, so it needs no SSH server and the game opens on its own screen.

- `play` asks `fun-time` for the latest good build, copies it over and starts it.
- `play --watch` waits for each new build, then restarts the game with it.
- `play --logs` copies the last run's log back to `fun-time`.

How it works: `nix run .#build-dev` on `fun-time` builds the Nix package and, only on success, points a `latest-dev` link at it. `play` resolves that link over SSH, then runs `nix copy --from ssh://<host>`. That brings the libraries along and sends only what changed. Plain `scp` of the binary is not enough, because a Nix-built program needs its libraries from `/nix/store`.

The laptop must also trust builds from `fun-time`: its Nix signing key goes in `trusted-public-keys`, and `build-dev` signs what it builds. Confirm this works before writing `play`; if the key is missing, create it on `fun-time` and give Chris the public half to add.

The laptop has no copy of the repo, so `build-dev` also publishes `play` itself through a second link. The first run fetches it with `nix copy`.

### Deck: `nix run .#deploy-deck`

Builds the container version on `fun-time` and copies it over SSH into `versions/<build>`, using the same launcher and folder layout as real updates. The Steam shortcut never changes.

This is for fast iteration only. Milestone M1 must be tested with real GitHub releases.

### Rules

- Scripts use the SSH names above. No addresses or key paths in the repo.
- **Never build with `target-cpu=native` or `x86-64-v3`.** The X230's CPU lacks AVX2, so such a build would crash there. Use the default x86-64 target.
- Every build shows its build number and jj change ID on screen, so it is obvious what is running.

### X230 graphics: a quick try, then move on

The HD 4000 may not work with Bevy's defaults. Spend at most 30 minutes on it. Appearance and frame rate do not matter. Run a stock Bevy 3D scene and stop at the first that works:

1. Default settings.
2. `WGPU_ALLOW_UNDERLYING_NONCOMPLIANT_ADAPTER=1`, because wgpu hides Vulkan drivers that report no conformance version.
3. `WGPU_BACKEND=gl WGPU_SETTINGS_PRIO=webgl2`. This needs a direct `wgpu` 30 dependency with the `gles` feature, enabled only in the laptop build.

If one works, have `play` set it. If a later graphics feature breaks the laptop, turn that feature off there or drop the laptop. **Do not hold back the Deck version.**

If none work, skip the laptop. Use the Deck plus a `--bot` player on `fun-time`.

## 8. Repo layout

```
flake.nix  flake.lock  rust-toolchain.toml  CLAUDE.md  PLAN.md
crates/
  game/       # Bevy app: input, rendering, UI
  sim/        # gameplay rules; runs headless
  net/        # iroh, identity, protocol
  updater/    # manifest, verify, unpack, switch
  launcher/   # tiny, static, no Bevy
xtask/        # packaging, binary checks, signing
```

Flake apps: `build-dev`, `build-deck`, `play`, `deploy-deck`, `provision`, `release`.

If Nix cannot see a newly created file, run `jj new` and retry. Do not switch to `path:.`, which copies `target/` into the store.

## 9. Milestones

Only one Deck is to hand at the moment. Use the X230, or a `--bot` on `fun-time`, as the second player. Items marked **[2 Decks]** wait until Chris finds the second one and do not block the next milestone.

### M0: Runs on the Deck
Build a first-person test scene with a gamepad-controlled camera and the build number on screen.

- [ ] X230 graphics tried for up to 30 minutes, and the result recorded
- [ ] If it works, `play` on the laptop fetches and starts the latest build
- [x] `deploy-deck` puts a new build on the Deck with one command
- [x] `nix run .#build-deck` output passes the binary checks (standard loader, no `/nix/store`, glibc 2.30; all needed libraries are SteamOS system libraries)
- [x] Launches from Gaming Mode with sticks, triggers and audio working (Chris, Deck OLED, 2026-12-26)
- [x] Holds 60 fps at 1280x800 with 50 moving objects and one shadowed light (Chris, 2026-12-26; vsync on, Deck frame limit 60). Note: the OLED panel runs at 90 Hz; a lower frame limit set in Steam caps the game regardless
- [ ] Steam button and overlay still work through the launcher. 2026-12-26: they work through the stand-in shell launcher (the Steam button opens the menu, exit works, and the … button opens Quick Settings). Re-check with the real launcher.
- [x] Record which Steam Linux Runtime the shortcut uses, if any: **none**. The shortcut has no compatibility tool, so the game runs directly on the host SteamOS (3.8.10, glibc 2.41), under gamescope, with Vulkan via RADV. Checked 2026-12-26. The sniper build target stays as-is, as the safe floor.

### M1: Updates
- [ ] Update from build 1 to 2 without leaving Gaming Mode
- [ ] A build that crashes on start rolls back by itself
- [ ] Altered archive, altered manifest and older build are all rejected
- [ ] Airplane mode still launches the game
- [ ] Losing Wi-Fi or power mid-download leaves the game playable
- [ ] The Deck updates from a real GitHub release
- [ ] **[2 Decks]** The friend's Deck does the same

### M2: Networking
One capsule per player in the test scene, with ping, packet loss and direct/relayed shown on screen. Never show IDs or addresses.

- [ ] After provisioning, joining takes one button press and no typing
- [ ] The Join button appears within 10 seconds of the other player starting
- [ ] A device that is not in `peers.toml` is refused
- [ ] Works on the same Wi-Fi
- [ ] Works with the Deck on a phone hotspot and the other player on home internet
- [ ] **[2 Decks]** Works between the two real homes
- [ ] Playable for 15 minutes with the relay forced; record the ping
- [ ] Sleep and wake the Deck as host and as guest, and it reconnects within 10 seconds
- [ ] Join a solo game in progress, leave, and rejoin
- [ ] Mismatched versions show "Update needed"

### M3: Vehicle feel
This is the biggest gameplay risk, so prove it before making content.

- [ ] One vehicle that is fun to drive alone
- [ ] Both players can enter, exit, drive and shoot from it
- [ ] Gunner aim is steady at top speed with 100 ms of added latency
- [ ] Ramming each other looks acceptable on both screens

### M4: First real game loop
One arena, one weapon, one vehicle and one enemy type, playable solo with drop-in join. Include the friendly-fire toggle. Ship it to the friend through the updater, then decide what the game becomes.

## 10. Testing

- The game has a `--bot` mode with no graphics that can host or join, drive and shoot. It runs on `fun-time`.
- `sim` runs headless with a fixed timestep and seeded randomness.
- Network tests use an in-process transport and must not contact public relays.
- Run regular tests with 100 ms latency, 20 ms jitter and 2% loss.
- Updater tests run against a local HTTP server that can truncate, corrupt and stall.
- Real Decks remain the only proof for M0 to M3. Ask Chris to run those checks; do not mark them done from a desktop run.

## 11. Starter CLAUDE.md

```
- Use jj for version control. Never run git commands.
- Work inside `nix develop`. Add tools through the flake.
- Never commit keys, device IDs, IP addresses or setup bundles.
- the-bluesmobile is background reading, not a template.
- Follow PLAN.md in milestone order. Hardware checks are done by Chris.
- Before each commit: cargo fmt, cargo clippy -- -D warnings, cargo test.
- Commit small, working steps with `jj commit -m`.
- Solo play is hosting with no guest. Do not add an offline code path.
- Edit code and use jj only on `fun-time`. The laptop session only runs builds and reports back.
- Publish a release only when Chris asks.
- Never tune code or graphics for the X230. The Deck is the target.
- Do not upgrade Bevy or its companion crates without asking.
```
