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
        xorg.libX11
        xorg.libXcursor
        xorg.libXi
        xorg.libXrandr
      ];
    in
    {
      devShells.${system}.default = pkgs.mkShell {
        packages = [ toolchain pkgs.pkg-config pkgs.clang pkgs.mold ] ++ buildInputs;
        LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath buildInputs;
      };

      formatter.${system} = pkgs.nixfmt-rfc-style;
    };
}
