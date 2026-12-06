# Local macOS UI automation

Jira Desk's native shell has a development-only macOS XCUITest harness. It
launches the real NSH AppKit runner with deterministic fixtures and checks
accessibility identity, navigation, and bounded native-window geometry.

## Requirements

- macOS on a supported arm64 or x86_64 host.
- Rust/Cargo and the repository toolchain.
- Xcode with the macOS SDK and XCTest.
- A logged-in Aqua desktop session. Headless or locked sessions are not
  supported for real-window checks.

The harness is local-only and is not run in CI. It requires no Jira account,
credentials, network access, keychain state, or Jira writes. Each fixture
starts with isolated data and state directories under the ignored `target/`
tree. Screenshots are captured from the fixture's native window and attached to
the local `.xcresult` bundle.

## Run fixtures

List scenarios or validate the Xcode project setup:

```bash
tools/macos-ui-automation/run.sh --list
tools/macos-ui-automation/run.sh --self-test
```

Run all fixtures, or select one scenario:

```bash
tools/macos-ui-automation/run.sh --nsh-suite
tools/macos-ui-automation/run.sh --nsh-scenario nsh-onboarding
tools/macos-ui-automation/run.sh --nsh-scenario nsh-workspace
tools/macos-ui-automation/run.sh --nsh-scenario nsh-compact
```

`--suite` and `--scenario` remain aliases for `--nsh-suite` and
`--nsh-scenario`. The short scenario aliases `onboarding`, `workspace`, and
`compact` are also accepted. Each run writes a separate `TestResults.xcresult`
and Xcode derived data beneath `target/ui-automation/`; pass an absolute
`--artifact-dir` to choose another ignored local directory.

The onboarding fixture checks the connection form and verifies that Enter
cannot submit a fixture. The workspace fixture opens a cached issue, checks the
desktop split and sidebar sizing, toggles the rail, and exercises navigation
and account settings. The compact fixture checks narrow-window navigation and
the single-pane issue detail/back flow.

The native fixture parser is gated behind the `ui-automation` Cargo feature.
Its data is synthetic and its actions are inert; fixture startup bypasses
environment credentials, saved logins, user caches, and network initialization.
The same fixture logic has headless coverage:

```bash
cargo test -p jira-nsh --features ui-automation
```

## Historical visual references

The PNGs in `ui/baselines/macos` are retained as historical design references
from the previous UI. The native XCUITest harness does not generate, compare,
or replace those files. Keep local screenshot evidence and result bundles under
`target/`; do not commit fixture screenshots or change the reference images as
part of a UI test run.
