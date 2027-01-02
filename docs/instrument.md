# Instrumentation

## APIs

- Use `tracing` for logs and traces.
- Use the OpenTelemetry metrics API for metrics.

## Event and span names

- Set `name:` on every permanent event, including DEBUG and TRACE.
- Name the component and, if needed, the object within it (`daemon`, `crawl.job`).
- Omit crate prefixes such as `registry.` in `registry.crawl.job.finished`.
- Use past tense for events and the base verb for spans.
- Use lowercase, `.` between components, and `_` between words.
- Keep dynamic values out of names.

| Kind  | Example                       |
|-------|-------------------------------|
| Event | `crawl.target.policy_changed` |
| Event | `crawl.job.finished`          |
| Span  | `crawl.job.execute`           |
| Event | `daemon.started`              |

## Messages

- Start with a lowercase letter.
- Preserve the casing of proper names and acronyms, including SQLite and HTTP.
- Omit the trailing period.
- Put dynamic values in fields instead of interpolating them into the message.

```rust
info!(name: "daemon.started", pid, "daemon started");
```

## Span boundaries

- Create a span for each incoming request or job execution.
- Add a child span when an operation warrants separate timing, such as an external HTTP request.
- Use a span to share context across related events.
- Avoid creating a span for every function call or loop iteration.

```text
crawl.job.execute
  ├── crawl.fetch
  └── crawl.result.persist
```

## Fields

- Put shared context on the span (e.g. `job_id` on `crawl.job.execute`).
- Put event-specific values on the event (e.g. `status` on `crawl.fetch.completed`).
- Avoid repeating parent span fields on events or child spans.
- Use a trace ID to look up span attributes only when the span was exported and the log carries that ID.
- Local logs show context only from enabled spans. `SYND_LOG` can filter out a parent span.
- The current `synd` subscriber writes local logs and does not export traces.

## Targets and filtering

- Omit `target` on events and spans.
- Filter by Rust module path prefix in `SYND_LOG`.

```sh
# Enable DEBUG for the registry's crawl modules and INFO elsewhere.
SYND_LOG=info,synd_registry::crawl=debug
```

## Event levels

- ERROR for failures that prevent completion and require intervention, such as a failed database migration.
- WARN for unusual conditions that warrant attention even though processing continues, such as a database write retry.
- INFO for events worth seeing during normal operation, such as daemon startup or subscription changes.
- DEBUG for details useful during investigation, such as individual fetch results, including expected failures.
- TRACE for fine-grained steps, especially those repeated in a loop, such as a scheduling decision for each feed.

## What to record

- Emit explicit start or stop events only when they matter to operators.
- Choose the level by impact. Returning `Err` alone does not warrant ERROR.
- Log errors where the application decides how to handle them.
- Skip error logging when propagating a failure.
