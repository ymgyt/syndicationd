{
  src,
  craneLib,
  lib,
  stdenv,
  cacert,
  libiconv,
  dockerTools,
  darwin,
  advisory-db,
}:
let
  darwinDeps = [
    libiconv
  ];

  filteredSrc = lib.cleanSourceWith {
    inherit src;
    filter =
      path: type:
      (lib.hasSuffix ".pem" path) # Load self signed certs to test
      || (lib.hasSuffix ".gql" path) # graphql query
      || (lib.hasSuffix "schema.json" path) # graphql schema
      || (lib.hasSuffix ".snap" path) # insta snapshots
      || (lib.hasSuffix ".sql" path) # SQLite migrations
      || (lib.hasSuffix "/db/history.toml" path) # Toasty migration history
      || (lib.hasSuffix ".json" path) # graphql fixtures
      || (lib.hasSuffix ".kvsd" path) # kvsd fixtures
      || (lib.hasSuffix ".xml" path) # rss fixtures
      || (lib.hasSuffix "categories.toml" path)
      ||
        # Default filter from crane (allow .rs files)
        (craneLib.filterCargoSources path type);
  };

  commonArgs = {
    src = filteredSrc;
    strictDeps = true;
    # Cargo.toml workspace.metadata.crane.version does not work
    version = "1";
    buildInputs = [ ] ++ lib.optionals stdenv.isDarwin darwinDeps;
    CARGO_PROFILE = "dev";
    SSL_CERT_FILE = "${cacert}/etc/ssl/certs/ca-bundle.crt";
  };

  workspaceCrate = craneLib.crateNameFromCargoToml { cargoToml = ../../Cargo.toml; };

  cargoArtifacts = craneLib.buildDepsOnly (
    commonArgs
    // {
      # Crane replaces our sources with stubs and strips package metadata, so Cargo
      # reports dependencies and workspace fields as unused. Suppress warnings only
      # while building the dependency cache.
      env.CARGO_BUILD_WARNINGS = "allow";
    }
  );

  individualCrateArgs = commonArgs // {
    doCheck = false;
    CARGO_PROFILE = "release";
  };

  dockerImageLabels = {
    "org.opencontainers.image.source" = "https://github.com/ymgyt/syndicationd";
  };

  # The synd crate owns the CLI binary; synd_term is a library crate
  synd = craneLib.buildPackage (
    individualCrateArgs
    // (
      let
        crate = craneLib.crateNameFromCargoToml { cargoToml = ../../crates/synd/Cargo.toml; };
      in
      {
        inherit (crate) pname;
        inherit (workspaceCrate) version;
        cargoExtraArgs = "--package ${crate.pname}";
      }
    )
  );
  syndImage = dockerTools.buildImage {
    name = "synd";
    tag = "latest";
    copyToRoot = dockerTools.caCertificates;
    config = {
      Cmd = [ "${synd}/bin/synd" ];
      Labels = dockerImageLabels;
    };
  };

  syndApi = craneLib.buildPackage (
    individualCrateArgs
    // (
      let
        crate = craneLib.crateNameFromCargoToml { cargoToml = ../../crates/synd_api/Cargo.toml; };
      in
      {
        inherit (crate) pname;
        inherit (workspaceCrate) version;
        cargoExtraArgs = "--package ${crate.pname}";
      }
    )
  );
  syndApiImage = dockerTools.buildImage {
    name = "synd-api";
    tag = "latest";
    copyToRoot = dockerTools.caCertificates;
    config = {
      Cmd = [ "${syndApi}/bin/synd-api" ];
      Labels = dockerImageLabels;
    };
  };
in
{
  checks = {
    clippy = craneLib.cargoClippy (
      commonArgs
      // {
        inherit cargoArtifacts;
        doInstallCargoArtifacts = false;
        cargoExtraArgs = "--locked --features integration";
        cargoClippyExtraArgs = "--workspace --all-targets -- --deny warnings";
      }
    );

    nextest = craneLib.cargoNextest (
      commonArgs
      // {
        inherit cargoArtifacts;
        doInstallCargoArtifacts = false;
        cargoExtraArgs = "--locked";
        cargoNextestExtraArgs = "--features integration --show-progress=none --status-level=slow";
        CARGO_PROFILE = "";
        RUST_LOG = "synd,integration=debug";
        RUST_BACKTRACE = "1";
      }
    );

    audit = craneLib.cargoAudit {
      inherit advisory-db;
      src = filteredSrc;
      cargoAuditExtraArgs =
        let
          ignoreAdvisories = lib.concatStrings (
            lib.strings.intersperse " " (
              map (x: "--ignore ${x}")
                (builtins.fromTOML (builtins.readFile ../../.cargo/audit.toml)).advisories.ignore
            )
          );
        in
        "${ignoreAdvisories}";
    };

    fmt = craneLib.cargoFmt commonArgs;
  };

  packages = {
    inherit synd;
    synd-image = syndImage;
    synd-api = syndApi;
    synd-api-image = syndApiImage;
    coverage = craneLib.cargoLlvmCov (
      commonArgs
      // {
        inherit cargoArtifacts;
        # cargo-llvm-cov instruments workspace crates, so it can reuse most
        # dependencies if we point it at the target directory Crane restores.
        # Each derivation gets its own copy, so coverage builds cannot affect nextest.
        preBuild = ''
          export CARGO_LLVM_COV_TARGET_DIR="$PWD/target"
        '';
        cargoLlvmCovExtraArgs = "--lcov --all-features --output-path $out  --ignore-filename-regex '(client/generated/.*.rs)'";
      }
    );
  };
  inherit darwinDeps;
}
