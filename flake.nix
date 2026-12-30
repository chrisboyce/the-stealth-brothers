{
  description = "The Stealth Brothers";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs = { self, nixpkgs, rust-overlay }:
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
        runtimeInputs = [ pkgs.coreutils pkgs.gnutar pkgs.jq pkgs.openssh pkgs.zstd buildDeck ];
        text = builtins.readFile ./scripts/deploy-deck.sh;
      };

      # Packaging and signing, built from the working copy with cargo.
      xtask = pkgs.writeShellApplication {
        name = "xtask";
        runtimeInputs = [ toolchain pkgs.stdenv.cc ];
        text = ''
          root=$(jj root)
          export CARGO_HOME="''${XDG_CACHE_HOME:-$HOME/.cache}/tsb/cargo-home"
          exec cargo run --quiet --locked --manifest-path "$root/Cargo.toml" -p xtask -- "$@"
        '';
      };

      provision = pkgs.writeShellApplication {
        name = "provision";
        runtimeInputs = [ pkgs.openssh xtask ];
        text = ''exec xtask provision "$@"'';
      };

      secretScan = pkgs.writeShellApplication {
        name = "secret-scan";
        runtimeInputs = with pkgs; [ coreutils gitleaks gnugrep ];
        text = builtins.readFile ./scripts/secret-scan.sh;
      };

      release = pkgs.writeShellApplication {
        name = "release";
        runtimeInputs = [ pkgs.coreutils pkgs.gh pkgs.gnused pkgs.jq pkgs.nix buildDeck secretScan xtask ];
        text = builtins.readFile ./scripts/release.sh;
      };

      app = drv: { type = "app"; program = pkgs.lib.getExe drv; };
    in
    {
      apps.${system} = {
        build-deck = app buildDeck;
        deploy-deck = app deployDeck;
        fetch-sniper = app fetchSniper;
        check-binary = app checkBinary;
        provision = app provision;
        release = app release;
        secret-scan = app secretScan;
        xtask = app xtask;
      };

      devShells.${system}.default = pkgs.mkShell {
        packages = [ toolchain pkgs.pkg-config pkgs.clang pkgs.mold ] ++ buildInputs;
        LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath buildInputs;
        # A Vulkan driver that needs no GPU, for `tsb --pictures`.
        TSB_SOFTWARE_VULKAN = "${pkgs.mesa}/share/vulkan/icd.d/lvp_icd.x86_64.json";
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
