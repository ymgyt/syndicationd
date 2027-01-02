# synd-api

syndicationd API service library

## Responsibility

`synd-api` is the transport boundary for syndicationd. It serves HTTP over
the daemon's Unix socket and owns GraphQL schema wiring, request limits,
shutdown, and observability. It delegates feed lifecycle operations to `synd-registry`,
which also owns their SQLite storage.

This crate is a library. The local daemon process is started through
`synd daemon serve`.

## Features

| Feature                | Description                          | Default |
| --                     | ---                                  | ---     |
| `introspection`        | Enable graphql introspection         | false   |
| `opentelemetry-stdout` | Enable opentelemetry stdout exporter | false   |
