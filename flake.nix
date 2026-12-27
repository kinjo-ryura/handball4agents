{
  description = "handball4agents の Rust 開発環境";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs =
    { nixpkgs, rust-overlay, ... }:
    let
      system = "aarch64-darwin";
      pkgs = import nixpkgs {
        inherit system;
        overlays = [ rust-overlay.overlays.default ];
      };
      # リンクは Xcode CLT の /usr/bin/cc に任せる（handball-toolkit の flake.nix と同じ。理由はそちらのコメント）。
      toolchain = (pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml).overrideAttrs {
        depsHostHostPropagated = [ ];
        propagatedBuildInputs = [ ];
        depsTargetTargetPropagated = [ ];
      };
    in
    {
      devShells.${system}.default = pkgs.mkShellNoCC { packages = [ toolchain ]; };
    };
}
