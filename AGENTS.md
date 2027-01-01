# Working on syndicationd

Follow [CONTRIBUTING.md](CONTRIBUTING.md) for development commands, checks,
and commit conventions. When adding or renaming operations or types, follow
the [API naming conventions](CONTRIBUTING.md#api-naming).

## Changes

- Keep each diff focused on a single concern.
- Separate unrelated refactoring and formatting from functional changes.
- Treat new public APIs, re-exports, and Cargo dependencies as
  architectural decisions.
- Review similar implementations and their tests before writing new code.
- Evolve the design incrementally as concrete needs arise.
- When a change exposes a design flaw, prefer fixing the underlying problem
  over adding a local workaround, even if the fix requires a larger refactor.

## Tests

- Before adding or extending tests, agree with the user on which behavior
  to verify and why.
- Test behavior in the crate that owns it.
- Check whether existing tests already cover the behavior before adding a new
  test.
- Make the intent of each test clear from its name and structure.
- Prefer a little repetition over helpers that obscure test inputs,
  actions, or expected outcomes.

## Comments

- Write for readers unfamiliar with the conversation or change history.
- Document what a type represents and what a method guarantees.
- Use inline comments to explain non-obvious decisions and constraints.

## References

These guidelines draw on the following projects:

- [Aya](https://github.com/aya-rs/aya/blob/414bc53931ee9564e48c4523f489871f6f885172/AGENTS.md) for keeping shared instructions in the contributor guide.
- [Nextest](https://github.com/nextest-rs/nextest/blob/1ac34fcf29d0256778ce68d07232136871504f11/AGENTS.md) for focused changes and incremental design.
- [rust-analyzer](https://github.com/rust-lang/rust-analyzer/blob/fbe7817207cf3e3163db4a1255bd5fad30cf91bd/AGENTS.md) for reviewing similar code and treating public APIs and dependencies as design decisions.
- [Ruff](https://github.com/astral-sh/ruff/blob/fc5a856609957ed5a9a58e6dabec5e636541eab5/AGENTS.md) for addressing underlying design flaws and keeping tests readable.
- [Tokio](https://github.com/tokio-rs/tokio/blob/a5f315c9d0f1b2ab1e382e5db2bcfbf680f964b7/docs/contributing/pull-requests.md#tests) for placing tests in the crate they exercise.
- [uv](https://github.com/astral-sh/uv/blob/26bb5c78b06c26b55bf29f766eeb5ab703ad0f1d/AGENTS.md) for checking existing coverage and keeping test inputs visible.
