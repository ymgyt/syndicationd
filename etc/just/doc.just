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
[no-cd]
build:
    mdbook build docs/mdbook

# Preview the user guide
[no-cd]
serve:
    mdbook serve docs/mdbook
