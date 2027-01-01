import '.base.just'

alias cov := coverage

# Run tests
default: unit integration

# Run unit tests
[no-cd]
unit *flags:
    cargo nextest run --lib --bins {{ flags }}

# Run integration tests
[no-cd]
integration *test_filter:
    cargo nextest run -p synd --test integration {{ test_filter }}

# Run integration test with debugging
[no-cd]
integration-debug *case:
	RUST_LOG="synd=debug,octocrab=debug" SYND_LOG_LOCATION="true" \
	cargo nextest run \
		-p synd --test integration {{ case }} \
		--no-capture

# Run cargo insta review
[no-cd]
review:
    cargo insta review

# Generate test coverage
[linux]
coverage *flags:
    nix run nixpkgs#cargo-llvm-cov -- llvm-cov nextest \
        --all-features --open \
        --ignore-filename-regex '(generated/.*.rs)' \
        {{ flags }}

[macos]
coverage:
    cargo llvm-cov nextest --all-features --open \
        --ignore-filename-regex '(integration_backend.rs|client/generated/.*.rs)'
