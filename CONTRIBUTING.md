# Contributing to Arca

Arca is a Windows application store written in Rust with GPUI Kit. Product scope, architecture rules and milestone gates are decided in [`AGENTS.md`](AGENTS.md) and [`PLAN.md`](PLAN.md); read both before changing behavior. Source capability evidence lives in [`docs/SOURCES.md`](docs/SOURCES.md) and decisions in [`docs/decisions/`](docs/decisions/).

## Build and check

```sh
cargo fmt --all -- --check
cargo check --workspace --all-targets --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

A change is ready for review when all four commands pass, the behavior has a test or direct evidence, and no unrelated files moved. Run `cargo run -p xtask -- notices --check` when you add, remove or upgrade a dependency.

## Ground rules

- **No host mutations without consent.** Tests use fixtures and fake providers. A live install, update or uninstall requires an explicitly authorized disposable Windows environment; never point a test at the developer's own machine.
- **Exact identities.** A display name is never a package identity. Route operations through `PackageRef` (provider + source + id); never match or migrate installations by name.
- **Provider output is untrusted.** Validate identifiers, pass argument vectors instead of shell strings, and keep parsing behind tested adapters with captured real output.
- **Honest states.** Missing managers, offline sources, unknown ownership and unsupported operations are normal states with their own UI; do not fake success, progress percentages or metadata.
- **Both languages.** Every user-facing string goes through `crates/arca-app/src/i18n.rs` with `en` and `zh-CN` entries; the parity test fails on a missing translation.
- **No silent scope changes.** Changing supported sources, trust policy, persisted formats or the license needs maintainer approval first; record consequential decisions in `docs/decisions/`.

## Commits and review

Keep commits small and described in the imperative ("fix: …", "feat: …", "test: …", "docs: …"). Include what you verified in the message body when a gate is not self-explanatory. Screenshots are required for visible UI changes and must come from the real app with real data.

## Reporting problems

Security issues: see [`SECURITY.md`](SECURITY.md). Everything else: open an issue with the Arca version, Windows build, the exact source-qualified package involved and the diagnostics text copied from Settings → Copy diagnostics (it redacts user paths, but review it before sharing).