# Performance notes

Measurements taken on the development host, on the same build that is committed.
They exist so regressions can be argued with numbers rather than impressions, and
so the plan's performance item has evidence instead of a claim.

## Method

- Host: Windows 11 build 10.0.26300 (x64, 12 logical cores, 175 % display scaling).
- Build: `cargo build --release -p arca-app --locked` from this commit.
- Startup, memory and idle CPU: `scripts/measure-performance.ps1` starts the release
  binary, waits for a visible window, lets it settle for 4 s, samples the process for
  10 s of idling and reports the CPU and memory it used meanwhile.
- Catalog cache: `cargo run -p xtask --locked -- bench-cache` writes, loads and reads
  back 4 872 fixture apps through the same `CatalogStore` the app uses, reporting the
  median of five runs after one warmup.
- Search over live sources: `cargo run -p xtask --locked -- bench-search` (needs the
  package managers to answer, so its numbers depend on the machine's sources).

## Results (2026-12-17)

| Measurement | Value | Conditions |
| --- | --- | --- |
| Cold start to a visible window | 511 ms | release build, first launch after a build |
| Working set after settling | 79.2 MiB | Discover open, no search performed |
| Private memory after settling | 88.9 MiB | same |
| Idle CPU, window unfocused | 0.78 % of one core | 10 s sample, 4 s after launch |
| Cache save (4 872 apps, 1.32 MB) | 10.5 ms | median of five runs |
| Cache load | 3.5 ms | same |
| Cached lookup (4 872 apps returned) | 5.3 ms | same |

Interpretation: a cached search answers in milliseconds, so the offline path is
not a user-visible wait. Startup is dominated by process launch and GPUI's first
frame rather than catalog work — no source is queried before the window appears.
Idle cost stays under one percent of a core, which is what the background
update pass relies on when the window is hidden.

## Not measured here

- Frame timing while scrolling or typing. GPUI exposes no frame counter to this
  build and the harness only gives screenshots, so any number would be invented
  rather than observed.
- Live WinGet/Scoop search latency. It depends on the installed clients and
  network conditions; `bench-search` prints it on demand instead of pinning it.
- Memory after a long session with every section opened. Reproduce with the
  measurement script pointed at a running build if that becomes a concern.