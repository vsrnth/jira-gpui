# Local UI testing

Jira Desk exercises its Native Shell UI with Rust headless tests from
`nsh-testing` 0.6.1. The e2e target starts the real app root and renderer with
synthetic fixture data on macOS and Linux, without a native window or desktop
session. These tests are local-only and are not run in CI. They use isolated
network and storage stubs and need no Jira credentials, network access,
keychain, Jira writes, uploads, or external services.

The repository pins `nsh-engine`, `nsh-testing`, and platform crates to 0.6.1.
Use the [official NSH documentation index](https://nsh.dev/llms.txt) to discover
framework docs, and the matching [Rust testing and trace guide
(0.6.1)](https://nsh.dev/versions/v0.6.1/docs/testing-and-trace/) for the
headless `Headless`, `StubNetwork`, `MemoryStorage`, selectors, and trace API.
The site may otherwise default to a newer release.

## List and run tests

List the integration journeys and select a test by name:

```bash
cargo test-e2e -- --list
cargo test-e2e
cargo test-e2e activity_read_opens_linked_issue
cargo test-e2e desktop::
```

`cargo test-e2e` expands to `cargo test --locked -p jira-nsh --features
ui-automation --test e2e`. Cargo appends a trailing name filter, so Rust's
normal substring filters work. The e2e suite runs scenarios with both macOS and
Linux desktop environment profiles against local fixtures.

The `desktop::` journeys resize one workspace through 1020, 1019 and 720 points
and back, check a draft after switching issues and sections, and open a cached
issue from Activity with Command-K on macOS or Ctrl-K on Linux. The draft test
checks the issue key and comment preview, then cancels the review. Each journey
checks that the HTTP request log and NSH storage remain empty.

`cargo test-ui` runs the package unit tests and the e2e target with the UI
feature enabled. Use `cargo test-all` for all workspace tests and targets:

```bash
cargo test-ui
cargo test-all
```

`cargo test-ui` expands to `cargo test --locked -p jira-nsh --features
ui-automation`; Cargo includes both package unit tests and its feature-gated e2e
target. `cargo test-all` expands to `cargo test --locked --workspace
--all-targets --features jira-nsh/ui-automation`. Lint app test targets with:

```bash
cargo clippy --locked -p jira-nsh --all-targets --features ui-automation -- -D warnings
```

To print the renderer's mount operations, bounds, and item counts by step for
one journey, serialize execution and retain output:

```bash
JIRA_NSH_TRACE=1 cargo test-e2e activity_read_opens_linked_issue -- --nocapture --test-threads=1
```

This trace is diagnostic, not a timing profiler, and can be verbose. Restrict
the name filter before enabling it.

## Measure local fixture performance

Run these opt-in tests one at a time with tracing off. The first command measures
filtering, typing and scrolling with 10,000 issues. The others measure Activity
and Team lists with 1,000 entries each and initial layout of a 500-comment
thread.

```bash
cargo test-ui --lib issues::list::tests::large -- --ignored --nocapture --test-threads=1
cargo test-ui --lib benchmark_secondary_lists -- --ignored --nocapture --test-threads=1
cargo test-ui --lib measure_long_thread -- --ignored --nocapture --test-threads=1
```

Compare repeated runs on the same machine with the same build profile. Record
the durations and mounted row or node counts where reported. These headless
measurements have no wall-clock pass threshold and do not measure native frame
rates.

## Preview a fixture manually

For a native window preview with synthetic local data:

```bash
cargo run --locked -p jira-nsh --features ui-automation -- --fixture workspace
# Compact layout with the stress dataset:
cargo run --locked -p jira-nsh --features ui-automation -- --fixture workspace-compact --fixture-data worst
```

This preview is separate from the automated assertions and does not exercise
Jira, platform integrations, or production credentials. The framework's
[Dev Server and Debugging docs (0.6.1)](https://nsh.dev/versions/v0.6.1/docs/dev-server-and-debugging/)
explain its optional `nsh run` development host. This project is a Rust Cargo
workspace app; its tests run directly through Cargo. The [NSH CLI
docs](https://nsh.dev/versions/v0.6.1/docs/cli/) describe `nsh test` and other
commands, which this repository does not require. It has no `nsh.json` or TSX
test setup. The [NSH MCP docs](https://nsh.dev/versions/v0.6.1/docs/mcp/)
describe an optional docs and preview integration, outside this workflow.

If all required dependencies and build artifacts are already cached, use Cargo
offline mode:

```bash
cargo test-e2e --offline activity_read_opens_linked_issue
cargo test-ui --offline
```

## Optional desktop evidence check

The local reviewer supplies a `uizze.visual-evidence.v1` receipt alongside
native captures of the existing system and its changes. Test commands do not
generate this receipt. Run from the repository root with the local receipt path.

```bash
python3 ui/verify_desktop_evidence.py target/ui-review/verified/visual-evidence.json
python3 -B -m unittest ui.test_verify_desktop_evidence
```

Use `macos` or `linux-wayland`, a `device` environment with logical dimensions
and the display scale in its name (e.g. `macOS at 2×`, default 1×). Each visual
check needs a result PNG and may include a before PNG. The checker verifies
declared passes, dimensions and local source and screenshot hashes. Inspect the
images separately and recapture affected views after source changes.

## Scope and limits

Headless tests cover deterministic component rendering, accessibility identity,
interaction behavior, selected issue handoffs, and layout values represented
by the NSH engine. The journey asserts that fixture actions make no HTTP requests or NSH storage
entries, then starts a fresh fixture to confirm its test state is isolated. These tests do not prove AppKit or GTK rendering, window-manager
behavior, Wayland integration, keychain behavior, notifications, portals, or
packaging. Use the native manual checks in [release validation](release.md) for
those platform boundaries.
