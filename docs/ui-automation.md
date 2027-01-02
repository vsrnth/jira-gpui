# Local UI testing

Jira Desk exercises its Native Shell UI with Rust headless tests from
`nsh-testing` 0.12.0. The e2e target starts the real app root and renderer with
synthetic fixture data on macOS and Linux, without a native window or desktop
session. These tests are local-only and are not run in CI. They use isolated
network and storage stubs and need no Jira credentials, network access,
keychain, Jira writes, uploads, or external services.

The repository pins `nsh-engine`, `nsh-testing`, and platform crates to 0.12.0.
See the [NSH testing and trace guide](https://nsh.dev/docs/testing-and-trace/)
for `Headless`, `StubNetwork`, `MemoryStorage`, selectors and tracing.
The [official NSH documentation index](https://nsh.dev/llms.txt) tracks
the latest release, which may differ from the pinned version.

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

## Native screenshots

Use the local screenshot workflow for every UI change on a supported
[desktop](../README.md#prerequisites). It needs a running macOS or Linux
Wayland session. Keep captures off CI and use synthetic fixtures only.
The Rust wrapper in [ui/native](../ui/native) enables `ui-automation` and
mounts a fixture root. Its TypeScript tests drive the native window with
[`nsh test`](https://nsh.dev/docs/testing-and-trace/#on-a-real-platform).
Keep all scenarios isolated from live Jira, credentials, network services
and Jira writes.

### One-time setup

Install the [NSH CLI](https://nsh.dev/docs/installation/) at the same
version as the app. The installer updates the `~/.local/bin/nsh`
link. Use a version-specific directory to keep other installations separate.
The CLI download and first build may need network access for dependencies.
The headless Cargo tests work without the CLI.

```bash
curl -fsSL https://nsh.dev/install.sh | \
  NSH_VERSION=v0.12.0 NSH_INSTALL_DIR="$HOME/.nsh/versions/0.12.0" sh
export PATH="$HOME/.local/bin:$PATH"
nsh --version
```

### Capture and compare

Run from the repository root. Choose the scenario that shows the change.
Omit the scenario on all three commands to run the full matrix. Each
scenario covers light and dark appearances at 720, 1020, 1360, 1366, 1440,
1920 and 2400 logical points wide.

| Scenario | Fixture state |
| --- | --- |
| `issues` | DESK-184 in the demo workspace |
| `epic` | DESK-171 with its direct child DESK-184 |
| `wide` | DESK-184 with a long description and list items |
| `comments` | An unsent comment draft on DESK-184 |
| `threads` | Two conversations with interleaved replies on DESK-179 |
| `inline-reply` | Unsent reply beneath Marco Silva’s child comment on DESK-179 |
| `reply-menu` | Comment options and a reply with an unavailable parent on DESK-176 |
| `activity` | DESK-184 in the Activity reader |
| `team` | DESK-184 in Team tracker |
| `settings` | The Issue scope editor |

```bash
# Before editing the UI, record the local reference once.
cargo test-visual --before issues

# After editing, repeat these two commands for each revision.
cargo test-visual issues
cargo test-visual-diff issues
```

Use the same desktop, display scale, fixture, selection and pane sizes for
both runs. For a missing state, extend the native test with a fixture-only
journey and wait for the expected view before capturing it. Keep the
[runner](../ui/visual) and test matrix in sync. For a new screen, record
the closest existing state before editing and document any unavailable
comparison.

Inspect the PNGs in `target/ui-review/native/before/issues/` and
`target/ui-review/native/result/issues/`. The comparison checks decoded
pixels. A nonzero exit can indicate changed pixels or a failed check, such
as a missing capture, stale result or changed display scale. Read the
output, inspect highlighted changes in `target/ui-review/native/diff/issues/`
and check wrapping, controls and selection. Report expected changes,
correct regressions and recapture. Keep the original reference until review
ends. Running `--before` again replaces it and invalidates the last result.
The checked-in historical images under `ui/baselines/` are separate from
these local references.

On macOS, NSH captures its own window without Screen Recording permission.
If it reports `screenshot drawn in process`, AppKit rendered the image
because the window server could not supply it. Note this in the review and
check effects such as blur or glass in the live fixture window. Use the
same capture method on both sides of a pixel comparison.

If a native run is blocked, record the reason and which views remain
unverified. Continue with the headless tests for the affected behavior.

## Preview a fixture manually

For a native window preview with synthetic local data:

```bash
cargo run --locked -p jira-nsh --features ui-automation -- --fixture workspace
# Compact layout with the stress dataset:
cargo run --locked -p jira-nsh --features ui-automation -- --fixture workspace-compact --fixture-data worst
```

Use this preview to check keyboard and pointer navigation, resizing and
scrolling. It runs through Cargo without the NSH CLI and does not exercise
Jira, platform integrations or production credentials.

If all required dependencies and build artifacts are already cached, use Cargo
offline mode:

```bash
cargo test-e2e --offline activity_read_opens_linked_issue
cargo test-ui --offline
```

## Check screenshot evidence

The capture runner writes a `uizze.visual-evidence.v1` receipt alongside
each scenario's PNGs. Verify the result against the current source files
from the repository root.

```bash
python3 ui/verify_desktop_evidence.py target/ui-review/native/result/issues/visual-evidence.json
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
by the NSH engine. The journeys check fixture isolation, including empty
network and storage logs. Native screenshots show AppKit or GTK rendering
on the desktop used for capture. Use the manual checks in
[release validation](release.md) for window management, Wayland integration,
keychain behavior, notifications, portals and packaging.
