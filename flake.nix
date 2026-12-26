{
  description = "The Stealth Brothers";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    crane.url = "github:ipetkov/crane";
  };

  outputs = { self, nixpkgs, rust-overlay, crane }:
    let
      system = "x86_64-linux";
      pkgs = import nixpkgs {
        inherit system;
        overlays = [ rust-overlay.overlays.default ];
      };
      toolchain = pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml;

      # Libraries Bevy needs at build time (headers) and run time (dlopen).
      buildInputs = with pkgs; [
        alsa-lib
        udev
        vulkan-loader
        libxkbcommon
        wayland
        libx11
        libxcursor
        libxi
        libxrandr
      ];

      # Native (Nix) build of the game, for the laptop. Dependencies are built
      # once in their own derivation, so a dev build recompiles only our code.
      craneLib = (crane.mkLib pkgs).overrideToolchain (_: toolchain);
      envOr = name: default:
        let v = builtins.getEnv name; in if v == "" then default else v;
      gameCommon = {
        pname = "tsb";
        version = "0.1.0";
        src = craneLib.cleanCargoSource ./.;
        strictDeps = true;
        nativeBuildInputs = [ pkgs.pkg-config pkgs.makeWrapper ];
        inherit buildInputs;
        cargoExtraArgs = "--locked -p tsb";
      };
      gameDeps = craneLib.buildDepsOnly gameCommon;
      # Build number and change ID come from build-dev, which runs this with
      # --impure. A pure build shows "dev" and "unknown".
      tsbDev = craneLib.buildPackage (gameCommon // {
        cargoArtifacts = gameDeps;
        doCheck = false;
        TSB_BUILD = envOr "TSB_BUILD" "dev";
        TSB_CHANGE = envOr "TSB_CHANGE" "unknown";
        # Vulkan, X11 and Wayland libraries are loaded at run time.
        postInstall = ''
          wrapProgram $out/bin/tsb \
            --prefix LD_LIBRARY_PATH : ${pkgs.lib.makeLibraryPath buildInputs}
        '';
      });

      # Runs on the laptop, which has no copy of the repo. It uses the
      # laptop's own nix for `nix copy`.
      play = pkgs.writeShellApplication {
        name = "play";
        excludeShellChecks = [ "SC2029" ];
        runtimeInputs = with pkgs; [ coreutils openssh procps ];
        text = builtins.readFile ./scripts/play.sh;
      };

      buildDev = pkgs.writeShellApplication {
        name = "build-dev";
        runtimeInputs = [ pkgs.coreutils ]; # nix and jj: the system ones
        text = builtins.readFile ./scripts/build-dev.sh;
      };

      checkBinary = pkgs.writeShellApplication {
        name = "check-binary";
        runtimeInputs = with pkgs; [ binutils coreutils gnugrep gnused ];
        text = builtins.readFile ./scripts/check-binary.sh;
      };

      fetchSniper = pkgs.writeShellApplication {
        name = "fetch-sniper";
        runtimeInputs = with pkgs; [ coreutils curl gnugrep gnused skopeo ];
        text = builtins.readFile ./scripts/fetch-sniper.sh;
      };

      # podman comes from the host (the one allowed host requirement).
      buildDeck = pkgs.writeShellApplication {
        name = "build-deck";
        runtimeInputs = [ pkgs.coreutils checkBinary fetchSniper ]; # jj: the system one, by decision (CLAUDE.md)
        runtimeEnv.TSB_TOOLCHAIN = "${toolchain}";
        text = builtins.readFile ./scripts/build-deck.sh;
      };

      deployDeck = pkgs.writeShellApplication {
        name = "deploy-deck";
        # Remote commands are built on this side on purpose.
        excludeShellChecks = [ "SC2029" ];
        runtimeInputs = [ pkgs.coreutils pkgs.openssh buildDeck ];
        text = builtins.readFile ./scripts/deploy-deck.sh;
      };

      app = drv: { type = "app"; program = pkgs.lib.getExe drv; };
    in
    {
      apps.${system} = {
        build-dev = app buildDev;
        build-deck = app buildDeck;
        play = app play;
        deploy-deck = app deployDeck;
        fetch-sniper = app fetchSniper;
        check-binary = app checkBinary;
      };

      packages.${system} = {
        tsb-dev = tsbDev;
        inherit play;
        default = tsbDev;
      };

      devShells.${system}.default = pkgs.mkShell {
        packages = [ toolchain pkgs.pkg-config pkgs.clang pkgs.mold ] ++ buildInputs;
        LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath buildInputs;
        # Cargo looks for subcommands (cargo-fmt, cargo-clippy) in
        # $CARGO_HOME/bin first. A user-level rustup there would install its
        # own toolchain, so give the shell its own CARGO_HOME.
        shellHook = ''
          export CARGO_HOME="''${XDG_CACHE_HOME:-$HOME/.cache}/tsb/cargo-home"
        '';
      };

      formatter.${system} = pkgs.nixfmt-rfc-style;
    };
}
