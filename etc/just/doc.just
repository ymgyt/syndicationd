import '.base.just'

# Build and open rustdoc
[no-cd]
open:
    cargo doc --open

# Open document with private items
[no-cd]
private:
    cargo doc --open --document-private-items --no-deps

# Build the user guide
build: (mdbook "build")

# Preview the user guide
serve: (mdbook "serve")

[private]
[no-cd]
mdbook action:
    $env.MDBOOK_PREPROCESSOR__VARIABLES__VARIABLES__VERSION = (open Cargo.toml | get workspace.package.version); mdbook {{action}} docs/mdbook
