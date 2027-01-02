# Design Principles

## Feed identity

`FeedId` identifies a registered feed. `FeedUrl` tells us where to fetch it.
A feed may move to another URL, and a URL may later serve a different feed.
The current database enforces a one-to-one mapping, but APIs and callers
must not rely on it.

Keep the rules for resolving a URL to a feed in the registry's
[`FeedResolver`](../crates/synd_registry/src/feed/resolver.rs).

## API

### Prefer idempotent mutations

### Separate creation from updates

### Reject conflicting creation requests

### Replace supplied fields and preserve omitted ones
