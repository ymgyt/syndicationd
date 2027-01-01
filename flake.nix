{
  description = "syndicationd";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };

    crane.url = "github:ipetkov/crane/v0.22.0";

    flake-utils.url = "github:numtide/flake-utils";

    advisory-db = {
      url = "github:rustsec/advisory-db";
      flake = false;
    };
  };

  outputs =
    {
      self,
      nixpkgs,
      crane,
      rust-overlay,
      flake-utils,
      advisory-db,
      ...
    }:
    flake-utils.lib.eachDefaultSystem (
      system:
      let
        overlays = [ (import rust-overlay) ];
        pkgs = import nixpkgs { inherit system overlays; };

        rustToolchain = pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml;

        craneLib = (crane.mkLib pkgs).overrideToolchain rustToolchain;

        synd = pkgs.callPackage ./etc/nix/crane.nix {
          inherit craneLib advisory-db;
          src = ./.;
        };

        ci_packages = with pkgs; [
          # >= 1.31.0 for modules
          just
          nushell # just set nu as shell
          cargo-bundle-licenses
          docker
        ];

        doc_packages = with pkgs; [
          mdbook
          mdbook-variables
        ];

        # Inherits from checks cargo-nextest, cargo-audit
        dev_packages =
          with pkgs;
          [
            cargo-dist
            cargo-insta
            typos
            opentelemetry-collector-contrib
            git-cliff
            cargo-release
            cargo-machete
            cargo-flamegraph
            oranda
            gnuplot # for rendering with criterion
            graphviz
            sqlite
          ]
          ++ ci_packages
          ++ doc_packages
          ## For cargo-release build
          ++ pkgs.lib.optionals pkgs.stdenv.isDarwin synd.darwinDeps;
      in
      {
        checks = {
          inherit (synd.checks)
            clippy
            nextest
            audit
            fmt
            ;
          typo = pkgs.callPackage ./etc/nix/typo.nix { src = ./.; };
        };

        packages = {
          default = self.packages."${system}".synd;
          inherit (synd.packages) synd synd-api;
        }
        // pkgs.lib.optionalAttrs (!pkgs.stdenv.isDarwin) {
          inherit (synd.packages) coverage synd-image synd-api-image;
        };

        apps.default =
          flake-utils.lib.mkApp {
            drv = synd.packages.synd;
            name = "synd";
          }
          // {
            meta.description = "terminal feed viewer";
          };

        devShells.default = craneLib.devShell {
          # Inherit inputs from checks
          checks = self.checks.${system};
          packages = dev_packages;
          shellHook = ''
            exec nu
          '';
        };

        devShells.docs = pkgs.mkShellNoCC {
          packages = doc_packages ++ [
            pkgs.just
            pkgs.nushell
          ];
        };

        devShells.ci = craneLib.devShell { packages = ci_packages; };

        formatter = pkgs.nixfmt;
      }
    );

  nixConfig = {
    extra-substituters = [ "https://syndicationd.cachix.org" ];
    extra-trusted-public-keys = [
      "syndicationd.cachix.org-1:qeH9C3xDqR831xEuDcfhGEUslMMjGroPPMOwiZfyiJQ="
    ];
  };
}
