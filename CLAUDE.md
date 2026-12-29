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
- Edit code and use jj only on `fun-time`. The laptop session only runs builds and reports back.
- Publish a release only when Chris asks.
- Never tune code or graphics for the X230. The Deck is the target.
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
- `nix run .#build-dev`: Nix build for the laptop. Signs it and updates `~/.local/state/tsb/latest-dev` (and `latest-play`).
- `play` (laptop only): `play`, `play --watch`, `play --logs`, `--gfx default|noncompliant|gl`.
- Deck logs: `~/.local/share/tsb/logs/last.log` (via `ssh steam-deck`). Laptop logs from `play --logs`: `~/.local/state/tsb/laptop-logs/`.

## Decisions

- jj is the exception to "tools come from the flake": use the system jj (0.24) and keep jj
  out of the flake. A much newer jj could upgrade the repo's storage beyond what 0.24 reads.

## Local state outside the repo (fun-time)

- Nix signing key for dev builds: `~/.config/tsb/keys/nix-signing.sec` (public half beside it, key name `fun-time-1`).
- Provisioning bundles: `~/.config/tsb/provision/` (never inside the repo).
