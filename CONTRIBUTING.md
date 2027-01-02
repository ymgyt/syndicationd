# Contributing

## Development

See [API design principles](docs/design.md) when changing mutations.

syndicationd uses [Nix](https://nixos.org/) to prepare the development and CI
toolchain. For installing Nix, refer to the
[Nix install documentation](https://github.com/DeterminateSystems/nix-installer).

Enter the development shell before running the project commands:

```sh
nix develop
```

### Application Topology

![Application overview](etc/dot/dist/overview.svg)

This diagram describes runtime interaction, not crate dependencies. For normal
development and user workflows, `synd` is the composition root. It resolves
CLI/configuration, asks `synd_daemon` to acquire a session, then either starts
`synd_term` for interactive use or runs a feed CLI subcommand.

`synd_daemon` owns the local daemon lifecycle. It resolves a runtime instance
from the configured SQLite database, serializes daemon startup with an instance
lock, starts or replaces the singleton daemon when needed, connects over the
platform runtime endpoint, and opens/closes protocol sessions. Platform-specific
placement and transport details should stay behind the `Runtime`/`Session` API.

A successful session gives the application a configured `client::Client`.
The TUI and runtime-backed CLI commands use that client to talk to the local API;
they should not start local API services or manage runtime sessions directly.

`synd_api` owns the daemon's API surface. It implements session endpoints and the
GraphQL/local API used by `synd_client`. Registry behavior stays in
`synd_registry`, with SQLite storage implemented in `registry::db`.

`synd_protocol` owns the small wire contracts shared by the client, API server,
and runtime daemon. Put session-open/session-close payloads, capability
negotiation, and other cross-process protocol contracts here instead of in
`synd_client` or `synd_api`.

### Workspace Packages

Workspace dependencies omit the `synd-` prefix in Rust paths. For example,
`synd-client` is imported as `client`. If a local module has the same name,
use an absolute path such as `::feed::feed::service` for the dependency.

| Package             | Description                                                       |
| ---                 | ---                                                               |
| `synd`             | Binary composition root for CLI, configuration, and runtime setup |
| `synd_stdx`        | Shared filesystem and time helpers                               |
| `synd_o11y`        | Tracing, metrics, and OpenTelemetry propagation                    |
| `synd_feed`        | Feed model, retrieval, and parsing                                |
| `synd_html`        | Feed excerpts, article retrieval, and HTML extraction             |
| `synd_protocol`    | Shared wire contracts for client/server session negotiation       |
| `synd_registry`    | Feed registry, subscription commands, event processing, and SQLite storage |
| `synd_api`         | GraphQL/local API server and daemon session endpoints             |
| `synd_client`      | Typed API client, GraphQL operations, and session protocol calls   |
| `synd_daemon`      | Runtime session acquisition and singleton daemon lifecycle        |
| `synd_term`        | TUI application and event loop                                    |

### API Naming

* Use the same operation names across the registry, GraphQL, client, and MCP
  (e.g. `subscribe` and `unsubscribe`).
* Use the same type names in GraphQL as in Rust. Discuss exceptions
  explicitly before introducing a different name.
* Use `get_` for a single item (e.g. `get_subscription`).
* Use `list_` for a collection (e.g. `list_subscriptions`), even when
  requesting only one page.
* Derive operation-specific type names from the full method name.
  * In the registry, use `Command` and `Output` (e.g. `SubscribeCommand`
    and `SubscribeOutput`).
  * In the client, use `Input` and `Output` (e.g. `ListSubscriptionsInput`
    and `ListSubscriptionsOutput`).
* In the client, reserve `Payload` for a combination of domain types.
  For example, `EntryPayload` contains an entry, its feed, and an optional
  subscription.
* Use `Fields` for internal client types that mirror the response during
  deserialization. Keep them local to `deserialize` when only that function
  needs them.
* Do not rename items with `use ... as` or `pub use ... as`. Anonymous
  imports (`as _`) are allowed.
  * Resolve name conflicts with a module path (e.g. `foo::Foo`).
  * For types we own, consider renaming the type at its definition first.
  * If a type needs another name, agree on the name and define a single
    shared `type` alias.

### Running Locally

The normal development path uses the local daemon-backed runtime:

```sh
just run term
```

This starts the `synd` binary, which acquires a runtime session by attaching to
or starting the local singleton daemon and then starts the TUI.

List available recipes with:

```sh
just
```

### Updating GraphQL Schema

Run `just graphiql` to inspect the schema locally. When changing the API,
update the affected queries in `crates/synd_client/src/client/graphql/query`
and their response types in `crates/synd_client/src/payload`.

## Testing

* `just lint`: run typo and clippy checks
* `just test`: run unit and integration tests
* `just test unit`: run unit tests with nextest
* `just test integration`: run integration tests
* `just bench`: run benchmarks
* `just bench flamegraph`: generate a flamegraph

For `synd-term` changes that touch feature-gated code, run both:

```sh
cargo clippy -p synd-term -- -D warnings
cargo clippy -p synd-term --all-features -- -D warnings
```

## Commit Message

Commit message should follow [conventional commit](https://www.conventionalcommits.org/en/v1.0.0/).  
type is one of the following.

| commit type | description                         |
|-------------|-------------------------------------|
| `feat`      | add a new feature                   |
| `style`     | tui style                           |
| `fix`       | bug fix                             |
| `perf`      | performance improvement             |
| `doc`       | documentation                       |
| `ci`        | continuous Integration and delivery |
| `refactor`  | refactoring                         |
| `chore`     | catch all                           |

- Use a single scope for the crate most affected, dropping the `synd_` prefix
  (e.g. `term` for `synd_term`). We use scopes to generate per-crate changelogs.
- For breaking changes, add `!` before the colon in the subject and describe
  the incompatibility in a `BREAKING CHANGE:` footer.

When an AI coding agent writes or materially changes the patch, add an
`Assisted-by: <agent>:<model-id>` trailer at the end of the commit message.
Put a blank line before the trailer block. Use the actual model ID when it is
known. If the agent is known but its model is unavailable, record the agent
name alone. Use one trailer per distinct agent and model that contributed.
Carry these trailers over to the final commit when squashing.

```text
fix(term): restore focus after closing a dialog

Assisted-by: Codex:gpt-6.2-sol
```

## For Maintainers

For information about CI, refer to [ci.md](/docs/ci.md).

### Record the README demo

On COSMIC, run `just demo` with Alacritty, Zellij, Nix, and Cargo installed.
The recipe builds [wlrec](https://github.com/ymgyt/wlrec) from `../wlrec` (override with `WLREC_DIR`).
Select the **synd demo** window when prompted. The recipe records a 1280×640 view of the terminal
to `etc/demo/demo.gif` and saves the article list from the same recording to `etc/demo/social-preview.png`.

Edit [feeds.json](etc/demo/feeds.json) to change subscriptions and `play_demo` in
[record.sh](etc/demo/record.sh) to change the recorded keys. Each run fetches current articles into a temporary database.

### Release Flow

`just release <patch|minor|major> [--execute]`

- Omit `--execute` for a dry run.
- `--execute` generates the changelog (requires `GITHUB_TOKEN`), publishes the workspace crates, and pushes the release tag.

### Update rust version

The project's rust version is managed in the [rust-toolchain.toml](./rust-toolchain.toml).  
If you encounter the following error after upgrading the Rust version and running `nix develop`:

```
error: Stable 1.x.y is not available  
```

In that case, execute `just nix update rust-overlay`.

## License

By contributing to `syndicationd`, you agree that your contributions will be dual-licensed under
the terms of the [`LICENSE-MIT`](./LICENSE-MIT) and [`LICENSE-APACHE`](./LICENSE-APACHE) files in the
root directory of this source tree.
