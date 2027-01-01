# The Stealth Brothers (TSB)

Co-op vehicle FPS for Steam Deck. PLAN.md is the source of truth; read it before
starting a milestone. Players see "The Stealth Brothers"; paths, crates,
binaries and the protocol use `tsb`. The repo is `the-stealth-brothers`.

## Rules

- Use jj for version control. Never run git commands (`jj git push`/`jj git fetch` are fine). Leave `.git` alone.
- Work inside `nix develop`. Add tools through the flake.
- Never commit keys, device IDs, IP addresses or setup bundles (code, tests, fixtures, docs, commit messages).
- the-bluesmobile is background reading, not a template.
- Follow PLAN.md in milestone order. Hardware checks are done by Chris; never mark them done from a desktop run.
- Before each commit: cargo fmt, cargo clippy -- -D warnings, cargo test.
- Commit small, working steps with `jj commit -m`.
- Solo play is hosting with no guest. Do not add an offline code path.
- Edit code and use jj only on `fun-time`.
- Publish a release only when Chris asks.
- Never build with `target-cpu=native` or `x86-64-v3`; use the default x86-64 target.
- Do not upgrade Bevy or its companion crates without asking.
- If Nix cannot see a new file, run `jj new` and retry. Never use `path:.`.

## Machines

- SSH names only: `steam-deck` (Chris's, OLED), `fun-time`, and the friend's Deck (LCD). The friend's Deck's SSH name contains a real name, so it lives only in Chris's `~/.ssh/config`; never write it in the repo. Scripts use `ssh -o BatchMode=yes`. No addresses or key paths in the repo.
- If a Deck does not answer, it is probably asleep: ask Chris to wake it.
- On either Deck, change only this game's own files (`~/.local/share/tsb/`) unless Chris agrees.
- `fun-time`'s local hostname is `desktop`; refer to it as `fun-time`.

## Flake apps

- `nix run .#deploy-deck`: build in the sniper container and install on `steam-deck` (fast iteration).
  For other Decks, give their SSH names: `nix run .#deploy-deck -- steam-deck <friend's Deck>`. It also writes
  `tsb.desktop` if missing; add the game to Steam once with `steamos-add-to-steam ~/.local/share/tsb/tsb.desktop`.
- `nix run .#build-deck`: Deck build only, into `dist/deck/tsb/`, plus binary checks.
- `nix run .#provision`: identity keys, in `~/.config/tsb/provision/`. `-- add FOLDER --name NAME [--ssh NAME]` makes a device, `-- install [FOLDER]` copies its files over SSH. Never replaces a key.
- Bot, as a second player: `TSB_HOME=~/.config/tsb/provision/bot cargo run --bin tsb -- --bot host|join [--relay-only|--same-network] [--protocol N]`. Do not leave it running: it takes the free place in Chris's game. Wrap it in `timeout`.
  Always build it first, from the change the Decks run: an old build has an old course, and its car drives through ramps.
  Add `--drive` (waits at the green car's wheel until someone takes its gun, then laps the track), `--race` (the same, flat out), `--road` (waits at the wheel at the start of the highway until someone takes its gun, then drives it flat out), `--gun` (gunner in a driven car), `--ram` (runs a free car into the driven one) or `--cover` (lies on the depot's ridge and shoots guards who know somebody is there, and those near its friend).
  `--delay MS` holds back what it sends, with jitter.
- Pictures and frame times without a window: `VK_ICD_FILENAMES=$TSB_SOFTWARE_VULKAN target/debug/tsb --pictures DIR [depot|close|highway|biome|smash|traffic|base|stop|farm]` in `nix develop`; `depot` leaves out the course, `close` looks at things from close by, `highway` drives flat out for 6000 frames, `biome` shows each biome, `smash` sends a car through things, `traffic` shows each vehicle from outside and from its seat, `base` shows a base in each biome, `stop` the checkpoints, `farm` the first farm (slow on fun-time: ask for single pictures, several at once). One picture's exact name, such as `close-1-guard`, makes only that one. On a Deck, leave out the variable.
- `nix run .#release`: test, build, package and sign into `dist/release/N`. Publishes only with `--publish`, which needs Chris's OK each time.
- `nix run .#secret-scan`: check tracked files and commit messages. Private words are listed in `~/.config/tsb/private-words`.
- `nix run .#xtask -- serve DIR [--kbps N] [--lan]`: serve a packaged release for trials; put its address in `~/.local/share/tsb/update-url` on the test install, and remove it afterwards.
  Give trial builds that should be rolled back a number no release will use (900 and up): a Deck never takes a build number it has rolled back.
- Deck logs: `~/.local/share/tsb/logs/last.log` on each Deck.

## Decisions

- jj is the exception to "tools come from the flake": use the system jj (0.24) and keep jj
  out of the flake. A much newer jj could upgrade the repo's storage beyond what 0.24 reads.

## Local state outside the repo (fun-time)

- Update signing key: `~/.config/tsb/keys/update-signing.key`. Losing it means reinstalling every Deck by hand; never replace it.
- GitHub release token: `~/.config/tsb/keys/github-token`. Never print either one.
- Provisioning bundles: `~/.config/tsb/provision/` (never inside the repo).
