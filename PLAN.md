# PLAN: The Stealth Brothers (TSB)

A co-op vehicle FPS for Steam Deck.

Handoff for the Claude Code session. Work through the milestones in order. M1 and M3 have passed on real hardware. Chris cleared gameplay to start on 2026-12-30, before the last M2 checks: the game between the two real homes may be a month or more off, and a phone hotspot stands in for it.

**Names:** show "The Stealth Brothers" to players (window title, menus, Steam shortcut). Use `tsb` for paths, crates, binaries and the network protocol. The repo is `the-stealth-brothers`.

## 1. What we are building

- First-person, fast-paced combat with vehicles.
- One person can play alone. The other can join a game already in progress.
- Built for two friends on Steam Decks. No matchmaking and no public lobbies.
- The whole game is an endless, generated highway that you drive along, with bases, checkpoints and patrols on the way (Chris, 2026-12-30; see M5).
- Two players is an expectation, not a rule. Store players in a list, identify them by ID, and never assume "the other player". Test and tune with two only; do not build UI or features for more.
- The Steam Deck is the only target.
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

These crate versions were checked together on 2026-12-26: Cargo resolves them to a single Bevy (0.20.1) and a single iroh (1.7.0). They were compiled together on 2026-12-29, on `fun-time` and in the sniper container. Physics steps and all the networking plugins start; two headless games played together through them, over the internet, the same day. Bevy 0.20.1 needs Rust 1.97.1 or newer.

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
- Put the protocol version in the ALPN, such as `tsb/5`. On mismatch, show "Update needed".

### Seeing who is playing

- A presence check has its own ALPN, `tsb-presence/1`, whose answer (protocol version, playing, room for you) never changes format. So "Update needed" shows in the menu, before anyone presses Join.
- It is answered while refusing the connection, before the game hears of it. Devices not in `peers.toml` are refused at the same point and learn nothing.
- Whoever asks is awake, so being asked makes a game ask back at once. That must happen only once per round: two games setting each other off flooded the relay and made it throttle them.
- A connection with nothing arriving for 15 seconds is dead. On a bad line a relayed one can stand still for several seconds and go on; 6 seconds dropped it far too often. The guest then dials again until it works or the player stops waiting. After sleep (seen as a gap in CLOCK_BOOTTIME) both sides drop old connections at once.
- Questions and answers get lost too. The last answer counts for 25 seconds, so that the Join button does not come and go.
- Finding a peer through iroh's lookup service and relays needs the internet, even for two Decks in one room: on 2026-12-30 a bad line hid the Join button for 8 minutes. So the game also asks the local network (mDNS, `nearby.rs`). That announces the device's ID and local address on that network only; the door still decides who gets in.
- The guest follows the host's game clock by running slightly faster or slower. Setting it from every (late) message made everything that moves by it jump.

### Identity: pre-loaded, never typed

Each device has a permanent iroh key, so its ID never changes, even when its IP address does. Chris creates everything once on `fun-time` with `nix run .#provision`:

1. Generate a key for each device: Chris's Deck, the friend's Deck and the `fun-time` bot.
2. Write one setup bundle per device, containing the installer, that device's own `identity.key`, and a `peers.toml` listing the names and IDs of the others. (Not built yet: the installer. Both Decks already have the game, so `provision install` copies the other two files over SSH.)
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
- Use SteamOS's `steamos-add-to-steam` with `tsb.desktop` for that last part. It added the shortcut on the friend's Deck (SteamOS 3.9.10, 2026-12-29), run over SSH with Steam open in Gaming Mode. As a fallback, document the manual "Add a Non-Steam Game" step with screenshots.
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
  state.json            # failed-start counter, builds that were rolled back
  update/               # scratch space for a download, emptied on every use
  update-url            # optional: replaces the GitHub address, for trials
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

- The updater starts once the game has marked its start as good, so the build kept as `previous` is always one that works.
- Dev builds from `deploy-deck` have no updater. Only builds made by `release` do (the `self-update` feature).
- The launcher itself is not replaced by updates, because a broken one could not roll back. Changing it takes a `deploy-deck`.

The manifest contains: build number, display version, protocol version, source revision, archive name, size and SHA-256.

### Release: `nix run .#release`

Without options it does everything except publish and leaves the result in `dist/release/N`. `--publish` also publishes. `--trial N` packages the working copy as build N for local trials.

A Deck needs one self-updating build installed by hand first: `nix run .#deploy-deck -- --release dist/release/N`.

Publishing needs a GitHub token limited to this repo with contents write access, in `~/.config/tsb/keys/github-token`. The deploy key that pushes code cannot create releases.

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
| `steam-deck` | Chris's Deck (OLED). The real target |
| Friend's Deck | LCD model. The real target, and the second player |

### SSH access (already set up by Chris)

| From | To | Command |
|---|---|---|
| `fun-time` | Chris's Deck | `ssh steam-deck` |
| `fun-time` | Friend's Deck | An SSH name kept only in Chris's `~/.ssh/config`, because it contains a real name |

- Use only these names. Addresses live in `~/.ssh/config` on `fun-time` and never go in the repo.
- Use `ssh -o BatchMode=yes` in scripts, so a problem fails instead of waiting for a prompt.
- If the agent has no key, ask Chris to run `ssh-add`. Never ask for, read or store a passphrase.
- If a Deck does not answer, it is probably asleep. Ask Chris to wake it.
- On either Deck, change only this game's own files unless Chris agrees.

### Deck: `nix run .#deploy-deck`

Builds the container version on `fun-time` and copies it over SSH into `versions/<build>`, using the same launcher and folder layout as real updates. The Steam shortcut never changes. It installs on `steam-deck` unless given SSH names, such as `nix run .#deploy-deck -- steam-deck <friend's Deck>`.

This is for fast iteration only. Milestone M1 must be tested with real GitHub releases.

### Rules

- Scripts use the SSH names above. No addresses or key paths in the repo.
- **Never build with `target-cpu=native` or `x86-64-v3`.** `native` would target `fun-time`'s CPU, not the Deck's. Use the default x86-64 target.
- Every build shows its build number and jj change ID on screen, so it is obvious what is running.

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

Flake apps: `build-deck`, `deploy-deck`, `provision`, `release`.

If Nix cannot see a newly created file, run `jj new` and retry. Do not switch to `path:.`, which copies `target/` into the store.

## 9. Milestones

Both Decks are to hand (since 2026-12-29). A `--bot` on `fun-time` can also stand in as the second player. Items marked **[2 Decks]** need both.

### M0: Runs on the Deck
Build a first-person test scene with a gamepad-controlled camera and the build number on screen.

- [x] `deploy-deck` puts a new build on the Deck with one command
- [x] `nix run .#build-deck` output passes the binary checks (standard loader, no `/nix/store`, glibc 2.30; all needed libraries are SteamOS system libraries)
- [x] Launches from Gaming Mode with sticks, triggers and audio working (Chris, Deck OLED, 2026-12-26)
- [x] Holds 60 fps at 1280x800 with 50 moving objects and one shadowed light (Chris, 2026-12-26; vsync on, Deck frame limit 60). Note: the OLED panel runs at 90 Hz; a lower frame limit set in Steam caps the game regardless
- [x] Steam button and overlay still work through the launcher (Chris, 2026-12-26, real static launcher; state.json counter reset to 0 after 10 s)
- [x] Record which Steam Linux Runtime the shortcut uses, if any: **none**. The shortcut has no compatibility tool, so the game runs directly on the host SteamOS (3.8.10, glibc 2.41), under gamescope, with Vulkan via RADV. Checked 2026-12-26. The sniper build target stays as-is, as the safe floor.
- [x] Friend's Deck (LCD, SteamOS 3.9.10): shows under Non-Steam, controls and audio work, 60 fps (Chris, 2026-12-29; state.json counter reset to 0)
- [x] Friend's Deck: Steam button works, then back to the game (Chris, 2026-12-29)
- [x] Chris's Deck: still works after its update to SteamOS 3.9.10 (Chris, 2026-12-29)
- [x] The crates in section 3 compile together with Bevy, and their smoke tests pass in the sniper container (glibc 2.30; 2026-12-29)

### M1: Updates
Built on 2026-12-29. On `fun-time`, with the Deck binaries and a local server: build 1 updated to 2 and restarted in the same process, a crashing build 3 rolled back to 2 and was not offered again, killing the game mid-download left build 1 working, and it started with no server. Automated tests cover altered, truncated and stalled downloads. M1 passed on the real Decks the same day.

- [x] Update from build 1 to 2 without leaving Gaming Mode (Chris, 2026-12-29)
- [x] A build that crashes on start rolls back by itself (Chris, 2026-12-29, with a trial build that exits at once: two failed starts, then back on build 2)
- [x] Altered archive, altered manifest and older build are all rejected (automated tests, and Chris's Deck against a trial server, 2026-12-29)
- [x] Airplane mode still launches the game (Chris, 2026-12-29, on the friend's Deck)
- [x] Losing Wi-Fi or power mid-download leaves the game playable (Chris, 2026-12-29: airplane mode, then a forced power-off, during a slow download; the download started again by itself both times)
- [x] The Deck updates from a real GitHub release (Chris, 2026-12-29)
- [x] **[2 Decks]** The friend's Deck does the same (Chris, 2026-12-29: build 1 to 2 from the GitHub release, without leaving Gaming Mode; controls and Steam button work after the restart)

### M2: Networking
One capsule per player in the test scene, with ping, packet loss and direct/relayed shown on screen. Never show IDs or addresses.

Built on 2026-12-29. Automated tests cover joining a game in progress, leaving and rejoining, a full game, a stranger, mismatched versions, and smooth movement with 100 ms latency, 20 ms jitter and 2% loss. Two bots on `fun-time` found each other through the public relays in 0.4 to 3.7 seconds (7 tries), and reconnected within a second of either one waking from a 20-second stop. That is not proof for the items below, which need the Decks. Things to know:
- The free relays throttle heavy senders, and n0 calls them suitable for development and hobby use only. The game sends under 3 kB/s with two players.
- Test builds have a "Connection test" button in the menus that forces the relay. Releases do not.
- The game logs ping, loss and path once a minute, so long sessions can be read back from `last.log`.

- [x] After provisioning, joining takes one button press and no typing (Chris, 2026-12-30, on both Decks)
- [x] The Join button appears within 10 seconds of the other player starting (Chris, 2026-12-30, same Wi-Fi: 3 seconds by the log, and it stays put)
- [ ] A device that is not in `peers.toml` is refused. Measured only, Chris has not checked it. Tried on 2026-12-30 against a headless player on the Deck: the stranger saw nothing to join in 40 seconds, while a known device got in within 2.
- [x] Works on the same Wi-Fi (Chris, 2026-12-30: direct, ping 18 ms median)
- [x] Works with the Deck on a phone hotspot and the other player on home internet. Chris, 2026-12-30: joined with no trouble and movement looked OK, but it was relayed (ping about 250 ms median, spikes of several seconds) and the connection dropped after about a minute, half a minute before the Deck changed networks. The home line was losing about 1 in 4 packets that day beyond the router. Second try (Chris, 2026-12-30): relayed for 5 minutes with no drops, 255 to 320 ms median ping, but the guest's view jittered. Passed (Chris, 2026-12-30: one Deck on the hotspot, one on home Wi-Fi, relayed, 3 minutes with no drops at 201 to 296 ms median ping, smooth. An earlier 5-minute game had no drops either.)
- [ ] **[2 Decks]** Works between the two real homes. Does not hold up gameplay (Chris, 2026-12-30): the friend lives far away and gets the second Deck only when they next meet, maybe a month or more off. Until then, one Deck on home Wi-Fi and one on a phone hotspot stands in for it.
- [ ] Playable for 15 minutes with the relay forced; record the ping. First try (Chris, 2026-12-30): lost the connection about once a minute, ping 58 to 1773 ms median, while the home internet dropped 5 to 29% of packets. With 15-second timeouts, two headless players on the Decks (not a pass, nobody played) lost the connection 3 times in 15 minutes: 5 steady minutes at 200 ms, later minutes with up to 4 s median ping. The same pair on direct Wi-Fi held 6 ms with no loss for 3 minutes. Repeat on a better internet connection. The longest relayed games with no drops so far are 5 and 3 minutes; it still needs one of 15.
- [x] Sleep and wake the Deck as host and as guest, and it reconnects within 10 seconds (Chris, 2026-12-30: 2 and 5 seconds by the logs)
- [x] Join a solo game in progress, leave, and rejoin (Chris, 2026-12-30)
- [x] Mismatched versions show "Update needed" (Chris, 2026-12-30)

### M3: Vehicle feel
This is the biggest gameplay risk, so prove it before making content.

- [x] One vehicle that is fun to drive alone (Chris, on the Deck, 2026-12-30: "Driving and sliding all feel fun and responsive")
- [x] Both players can enter, exit, drive and shoot from it (Chris, on both Decks, same Wi-Fi, 2026-12-30)
- [x] Gunner aim is steady at top speed with 100 ms of added latency (Chris, on the Deck, 2026-12-30: a bot drove at up to 30 m/s of the car's 32, over jumps, holding back its updates 100 ms)
- [x] Ramming each other looks acceptable on both screens (Chris, on both Decks, same Wi-Fi, 2026-12-30; not yet with a slow connection)

How it works:

- A car has a driver's seat and a gunner's seat. The host hands out seats. The driver's device simulates the car; the host simulates empty cars.
- Everyone else shows a car a little in the past, blended from the driver's updates: 100 ms when they arrive evenly, up to 400 ms when a relay delivers them in bursts. It stays a solid body, pulled to the reported position by a spring, so it gives way when rammed and then settles where its driver says it is.
- The gun is steadied against the world: it does not turn or tilt with the car. Chris likes this; keep it.
- Keep both views, first-person and chase, on R3 (Chris, 2026-12-30).
- Driving help ("full" or "a little" in the menu) keeps the car upright and out of spins. A flipped car rights itself after a second.
- The driver's device counts crashes and tells the others, because a late update looks just like a crash. This made the protocol version 3, so both Decks must be updated together.

Measured on 2026-12-30:

- On both Decks, same Wi-Fi, 2026-12-30: Chris saw no jitter on the other Deck's view of the car being driven around. No added latency.
- Bots between the two Decks, 100 ms and jitter added to the driver's updates: stayed connected with 0% loss, up to 22 m/s, and the gunner bot kept targets down.
- Bots between the two Decks, ramming a standing car with the delay on both sides: the struck car was pushed and both Decks agreed on where it came to rest. Two moving cars have only been rammed in the simulated-network test.
- Simulated 100 ms, 20 ms jitter and 2% loss, on `fun-time`: the gunner's view shook 2.6 mm (median) and 13.8 mm (99th percentile), against the driver's own 1.7 and 13.0.
- Drawing the course with `--pictures`: 3.9 to 4.0 ms a frame (median), 5.1 to 6.1 ms (99th percentile) on the Decks. This leaves out the screen, HUD, sound and network.

Through a relay (Chris, 2026-12-30, one Deck on a hotspot): the other player's car jittered, made crash sounds when nothing was hit, and sometimes settled after a crash. Cause: updates came 200 to 400 ms unevenly, and playback only allowed for 100. In a test that imitates that connection, 99% of frames now change the drawn speed by less than about 25 mm a frame (it was 740; the driver's own is 16), and both players hear the same crashes. Confirmed by Chris on both Decks, 2026-12-30: the gunner's view is perfectly smooth, no false crash sounds, and crashes settle naturally. Turns can show up to about a second late when packets are lost, but it never feels jittery.

### M4: The first base is fun
The fuel depot, built from plain blocks. The order of M4, M5 and M6 was agreed by Chris on 2026-12-30.

- [x] The depot is fun alone (Chris, on the Deck, 2026-12-30: "pretty fun so far"; went in through the hole in the fence and cut the alarm in time. Both Decks were connected, same Wi-Fi, 4 minutes at 5 to 7 ms with no drops)
- [ ] **[2 Decks]** The depot is fun together: one on the ridge with the rifle, one sneaking in, and also when it goes wrong. (Chris, 2026-12-30, with both Decks on the same Wi-Fi and the second one in the gun seat: "a lot of ways to approach sneakily", guards "pretty good without being omniscient or overly dumb", "everything is pretty satisfying". Not yet played as two on foot)
- [ ] Holds 60 fps during a fight, on both Decks (Chris, 2026-12-30: "definitely smooth"; not yet said of both Decks in a fight)

How it works:

- The depot had its own land beside the driving course at first. Since M5 it stands along the highway.
- Its shape is in `crates/sim/src/depot.rs`, in plan coordinates (metres along the road and away from the ridge), and only its `Site` turns those into the world. Keep it so: a depot can stand anywhere along the highway, on either side of it.
- The plan guarantees a sneaky way in (the gully, then the hole in the fence), a way through the gate, a ridge to watch and shoot from, and a bank to jump the fence. `depot_tests.rs` checks each of these in the game's own physics.
- Crates, barrels, sandbags, a lorry and more give cover (Chris found the first version sparse). `nav.rs` and `depot_tests.rs` check that they stay off the guards' rounds and out of the way of a car through the gate, over the bank or round the tanks.
- Six guards. A guard who sees somebody shouts after a moment, and then the others know. One runs for the alarm box; stopping that one wins time until the next tries. The alarm brings one truck with three more guards, once ("a single truck is fine for now", Chris, 2026-12-30; more if it is too easy).
- The rifle is quiet, the automatic is not. The knife kills from behind. Aim slows down a little on guards.
- Down means 30 seconds in which the other player can help, still able to fire a pistol, and after that back at the ridge. If everybody is down, the base starts again.
- Loot counts for both players. For now the two stashes are only counted.
- As in section 5: the host runs the guards and all health; each player decides what their own shots hit.

Not in it yet: friendly fire and its setting, anything inside the stashes, a sky drop instead of coming back at the ridge, shuffled guards and loot.

### M5: The endless highway
The shape of the whole game (Chris, 2026-12-30). A browser demo of it exists ("Endless highway" in Chris's Claude project); it is an experiment to learn from, not code to copy.

What Chris asked for:

- A window into a generated world that we drive through. No need for it to persist, or to go back except in a chase.
- A highway with frontage roads that twist off and rejoin, not just two lanes.
- Patrols, checkpoints and bases along the way, some on the highway and some on side roads.
- Drive until the car crashes or blows up, then find more trouble and hopefully another car.
- It goes on forever, instead of replaying the same places. Bases keep the ideas of the first one: a sneaky path, driving through the gate, an overwatch spot.
- Later, driving off into the desert to explore.

Our own ideas for building it, to change freely:

- Each stretch depends only on the map number and its place in the road network, so both Decks build the same land and only the map number is sent. What is wrecked far behind is forgotten.
- The window must cover both players when they are apart.
- Move the world's origin along with the players, because positions lose precision far from it.

Checks:

- [x] Roads that split and rejoin are generated ahead and removed behind, the same on both Decks (proven by tests on `fun-time`: both players build the same land from the map number)
- [x] The depot stands along such a road, on its own land, with all its ways in (`depot_tests.rs`, on both sides of the road)
- [ ] It runs smoothly at top speed on both Decks (Chris). Try this early, with plain ground: it is the biggest risk. Measured on 2026-12-30 with `--pictures DIR highway` on both Decks: 4.2 and 4.4 ms a frame, 99% under 6 ms, a few single frames of 20 to 40 ms. Chris saw no stutters on 2026-12-30, with ODeck in the gun seat; ODeck's own frame times will be in its log from the next build on
- [ ] **[2 Decks]** Driving far apart, and turning back, both work (a test has two players 7 km apart who meet again and share a car; Chris drove away "a bit" but has not met up again yet)

How it works:

- `crates/sim/src/land.rs` makes the land from the map number alone, in sections of 768 m: roads, frontage roads, ground, plants, signs, jumps, and which sections have a depot. The host picks the map number and sends it. Nothing else about the land is sent.
- `ground.rs` gives the land its solid ground, in tiles around everything that moves, and takes it away behind. The host has ground around both players and around cars that still roll. A car with no ground yet is held still instead of falling. `highway.rs` in the game draws it, with coarser tiles further away.
- Each Deck keeps itself near zero: when it gets far from zero it moves its own world by whole steps of 1024 m along the road (`crates/net/src/origin.rs`). Positions are sent together with the sender's step, so the two never have to agree.
- A depot wakes when somebody comes within 360 m and is forgotten beyond 900 m, so coming back later finds it fresh. Two can be awake at once, one for each player. Cars left far behind are cleared away.
- The game starts on the highway beside a jeep. The menu goes to the friend, to the driving course, and back to the highway.
- This is protocol 5, so both Decks must be updated together.
- `highway_tests.rs` drives a car several kilometres and back, starts far down the road, and puts two players at different depots.

### M5b: Close-up look
Chosen by Chris (option "A"), after the highway is proven on the Decks and before M6: surface detail and rounder models, for things seen from close by.

How it works:

- One shader (`surface.wesl`) draws every model: paint chips, rust, wood grain, camouflage and sand, at the half wear Chris chose. A model says what each piece is made of. The pattern comes from one small picture made at the start.
- Things have a plain and a rounder model (`detail.rs`). The rounder one shows when a thing looks big enough, about 34 m away by eye and further through the scope. Crops have three models. One fades into the other (`fade.rs`), and nothing pops (2026-12-31, after Chris saw it on the corn).
- Not in yet, from the same browser demo: contact shading, sky light, marks, clutter, air.

- [x] The new look is in the game
- [x] Frame times measured on both Decks, at the depot and at top speed on the highway. On 2026-12-30, with `--pictures`, CDeck and ODeck, middle frame: depot 4.7 and 4.7 ms before, 5.0 and 5.1 after; highway 4.2 and 4.3 before, 4.9 and 5.1 after. 95% are under 8.5 ms at the depot and 6.5 on the highway; a 60 fps frame has 16.7
- [ ] Chris likes it on the Deck

### M5c: Biomes along the highway
Chosen by Chris on 2026-12-31 from a browser demo: farmland, mountains and coast beside the desert, with gradual changes on the way, "not too abrupt". All eight biomes of the demo are wanted later.

How it works:

- `crates/sim/src/biome.rs` says what lies where along the road, from the map number and the distance alone. One biome lasts about 3.6 km, and the last 1.4 km of it turn into the next. A biome only follows one that it goes well with. A new biome needs a line in each function there, its plants and buildings in `land.rs`, and its colours in the game's `highway.rs`.
- Hills, bends, plants, grass, ground colours, sky and haze are all mixed by the same share, so none of them changes at a line.
- Farmland has fields, barns, silos and wind turbines. Corn and sunflowers hide people from guards; wheat is too low. Mountains have forests, log cabins and lookout towers. The coast has the sea on one side, palms, boats and lighthouses. The sea slows cars and pushes them back to the beach.
- Things to drive through stand along the road: bales, fruit stands, scarecrows, rails, logs, boxes, cones, parasols, tumbleweeds. Crops are pressed flat (`smash.rs`). They are only for show: each Deck works them out from where the cars are, nothing is sent, and they do not slow a car.
- This is protocol 6, so both Decks must be updated together.
- Depots have the ground, grass and plants of the land around them since M6.2. The farm (M6.2) belongs to the farmland.

- [x] The land is the same for both players, roads stay out of the sea and every biome has its own things (tests)
- [x] Frame times measured on both Decks. On 2026-12-31, with `--pictures`, CDeck and ODeck, middle frame: highway at top speed 5.0 and 5.3 ms (99% under 7.7, a few single frames of 18 to 27), standing beside the road in a biome 4.5 to 5.2, depot 4.9 and 4.9, a jeep going through corn seen from inside the corn 7.8 and 5.9. The drive goes through mountains and farmland only; the coast was measured standing still
- [ ] Holds 60 fps on both Decks (Chris)
- [ ] Chris likes the biomes and the way they change, on the Deck
- [ ] **[2 Decks]** Both see the same land, and the same things knocked over by either car (to be checked in one drive with the traffic of M6)

### M6: Variety
Variety matters most to Chris: different layouts and contents, not the same things shuffled.

The order, agreed by Chris on 2026-12-31:

1. **Traffic**: each biome's own vehicles, which react to the players and can be borrowed. Patrols and convoys can build on it later.
2. **Bases that belong**: depots on the right ground for their biome, then checkpoints and a second kind of base.
3. **Atmosphere**: weather, time of day, animals and birds.
4. **The other four biomes** of the demo: snow pass, burnt forest, canyon and marsh, with terrain that gives different cover from area to area.
5. **Hideouts**: places to repair, sell and store.

Later, or as part of these:

- Patrols and convoys.
- About hideouts: buildings or lots we come across now and then, to repair, buy, sell and store (Chris). Our idea: what you store turns up at the next one.
- Large compounds with multi-story buildings "that take a bit of strategy to do quietly and time as well", and more things standing about, such as crates (Chris, 2026-12-30). Our idea: first prove one building with two floors and guards on the stairs, because guards find their way on flat ground only.
- A second seat that is more than a gun, jumping onto trucks, hacking, a train: see the design summary in Chris's Claude project.

#### M6.1: Traffic

How it works:

- `crates/sim/src/ride.rs` has the numbers of everything that can be driven: nine new vehicles besides the jeeps and the guards' truck, and which of them belong to which biome. Tankers in the desert, tractors on farmland, logging trucks and campers in the mountains, ice cream vans, sports cars and a tour bus on the coast. The game's `vehicles.rs` draws them.
- `crates/sim/src/traffic.rs` drives them, on the host. Strangers keep to their lane, follow, overtake, stop and hoot for people on foot, swerve for a car on the wrong side, and pull over for a horn (B at the wheel). Shots, bangs and bumps frighten them: some flee, some stop on the verge, and some leave their car behind.
- There is solid ground only around the players. Further off, cars glide along the road without physics, and take up driving where the ground begins.
- Anybody can climb on a stranger's car and ride along, and shoot with their own guns from there. The driver's door opens only when the car is slow, or for whoever is aboard already. Then the stranger gets out and runs, which is only for show.
- A car is told in whole numbers, and strangers far away less often than those close by, to keep a relayed game light.
- This is protocol 7, so both Decks must be updated together.
- Not in yet: traffic on side roads, loads that spill, tankers that explode, patrols and checkpoints, and whatever the demo's traffic does around those.

- [x] Every vehicle drives the highway, traffic keeps flowing, and both players see the same cars move smoothly over a bad link (tests)
- [x] Frame times measured on both Decks. On 2026-12-31, with `--pictures highway` at top speed in traffic, CDeck and ODeck: middle frame 5.7 and 5.8 ms, 99% under 7.7; about 0.8 ms more than without traffic. The few single frames of 20 to 80 ms are mostly the pictures being saved; one of about 57 ms, a few seconds in, comes without traffic too
- [x] Bots, one on CDeck and one on `fun-time`, down the highway together for a minute: the host sent about 6 kB/s, 0% loss, no errors
- [ ] Holds 60 fps on both Decks in traffic (Chris)
- [x] Chris likes how strangers drive and react, and the vehicles to borrow (Chris, 2026-12-31: "Traffic is great!", "Grabbing vehicles worked a treat")
- [x] **[2 Decks]** Both see the same traffic (Chris, 2026-12-31, over local Wi-Fi: "very smooth and consistent between decks")
- [ ] **[2 Decks]** One rides along while the other drives, and M5c's check of the land and the things knocked over

#### M6.2: Bases that belong

Depots on the ground of their biome came first (M5c). Then checkpoints:

- `crates/sim/src/base.rs` has what all bases share, and a `Plan` says what one kind is like: `depot.rs`, `checkpoint.rs` and `farm.rs`. A new kind needs a plan, a place in `land.rs`, and its models in the game's `depot.rs`.
- The first checkpoint comes right after the first depot. Later about two in three stretches between depots have one. A sign warns 230 m before it.
- Five guards, a barrier across each lane, a hut, a stash and a jeep. Strangers queue, and the guards let them through one after the other, unless there is trouble.
- The loud way is straight through the barriers. The quiet ways: a ridge beside the road to look and shoot down from, a dirt track behind it that goes around, crops and rocks to creep down through, and a borrowed car. Whoever drives slowly in an unarmed stranger's car, with nobody riding along, is taken for a stranger and let through.
- Once every guard is down, the barriers stay up. There is no alarm box and no truck.
- This is protocol 8, so both Decks must be updated together.

- [x] Every way past it works, strangers queue and hit nothing, and the ridge has a clear view on every map tried (tests)
- [x] Frame times measured on both Decks. On 2026-12-31, with `--pictures highway`, CDeck and ODeck: middle frame 5.9 and 6.0 ms, 99% under 8.2. Single frames of about 20 ms, now and then up to 50, come every ten seconds or so at top speed, with or without checkpoints
- [ ] Chris likes going through loudly and quietly
- [ ] **[2 Decks]** One scouts from the ridge while the other drives through

Then the farm, the base of the farmland (approved by Chris on 2027-01-01: "The farm sounds fun as you've described it!"; map in the project library, `farm-map`):

- `crates/sim/src/farm.rs` has its plan, and the game's `farm.rs` draws it. In the farmland most of the places for a depot have a farm instead, so the first one is usually 4 to 15 km from the start. Signs with a barn on them point to it. Nothing else passes a farm: no side roads, only its own track.
- Seven guards. One looks down from a walkway on a silo, so corn close to the silos hides nobody from them. The hill across the road sees most of the guards, but not the alarm box, which is in the barn.
- The quiet way: through the corn in the west, a gap in the fence and the small door at the back of the barn, once the friend on the hill has shot the one on the silo.
- The loud way: a car breaks through the gate, any piece of the wooden fence, and the boards at the back of the barn.
- If the alarm rings, three more guards come by truck up the track through the corn. Three stashes, a fuel tank, and a sports car in the shed.
- This is protocol 9, so both Decks must be updated together.

- [x] The hill has a clear view on every map tried, corn hides people except near the silos, and the quiet way, the barn, the fence and the truck work (tests)
- [x] Frame times measured on both Decks. On 2026-12-31, CDeck and ODeck, middle frame: 5.9 and 5.9 ms on the highway at top speed (99% under 7.7), and 5.7 and 5.8 ms at a farm with `--pictures farm`. The slow frames there, 20 to 44 ms, are about where pictures are saved and the view jumps, so they say little about playing
- [ ] Chris likes the farm, loudly and quietly
- [ ] **[2 Decks]** One on the hill, one in the corn

Frame rate: 60 fps while there is room. Chris would rather have better graphics at 45 fps than plainer ones at 60 (2026-12-31), so 45 is the floor if they ever need it. With the finer corn there is no need yet: on 2026-12-31 both Decks took 5.9 ms for the middle frame on the highway and under 8 ms for 99% of them.

## 10. Testing

- The game has a `--bot` mode with no graphics that can host or join, walk about, drive, shoot, ram, and cover a friend at the depot. It runs on `fun-time`.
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
- Edit code and use jj only on `fun-time`.
- Publish a release only when Chris asks.
- Do not upgrade Bevy or its companion crates without asking.
```
