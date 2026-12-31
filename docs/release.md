# Release and validation

Native Shell (`jira-nsh`) is the only application package in the current
workspace. The Linux AppImage and macOS DMG workflows build it on native
platform runners. The workflows also retain package detection for historical
source tags that predate `apps/nsh`; those tags can still rebuild their original
GPUI package from the checked-out historical source.

## Supported Linux artifact

Linux x86_64 on native Wayland is supported and distributed as an AppImage.
The shipped Native Shell application uses GTK 4.14 or newer to build. X11 is
not a supported runtime target. Instructions and host-library notes are in
[`packaging/appimage/README.md`](../packaging/appimage/README.md). Linux
release behavior includes per-user desktop registration, Wayland title-bar
controls, Freedesktop notifications, and XDG portal/runtime smoke checks.

Build natively on Linux with GTK 4.14 or newer and the required Wayland
development libraries:

```bash
VERSION=0.1.4-local \
  LINUXDEPLOY=/path/to/linuxdeploy \
  APPIMAGETOOL=/path/to/appimagetool \
  APPIMAGE_RUNTIME=/path/to/pinned/runtime-x86_64 \
  packaging/appimage/build-appimage.sh
```

`APPIMAGE_RUNTIME` is optional for local experiments but should be a pinned,
verified runtime for reproducible builds. The script refuses to overwrite an
existing AppImage or checksum. It produces an AppImage and adjacent SHA-256
checksum. The build stages the Native Shell binary using the established
`jira-gpui` executable basename to preserve desktop registration and artifact
compatibility; the current Cargo package remains `jira-nsh`. AppImage
inspection works without FUSE; see the packaging README for exact commands.
Ubuntu 24.04's ImageMagick 6 requires the compatibility launcher used by CI.

## Supported macOS artifact

Native macOS 14 or later on arm64 and x86_64 is supported and packaged as a
DMG. Build on a native macOS host using the instructions in
[`packaging/macos/README.md`](../packaging/macos/README.md):

```sh
VERSION=0.1.34-local packaging/macos/build-dmg.sh
```

The script selects the host architecture from `uname`, builds and validates a
signed `Jira Desk.app`, and writes a compressed read-only DMG plus adjacent
SHA-256 checksum under `dist/`. Use `--skip-build` only with an existing
release binary built for that host. This procedure does not cross-compile;
macOS validation is independent of Linux AppImage validation. The bundle ID,
bundle name, local state paths, and executable basename remain compatible
with existing installations.

To inspect a DMG on its native macOS build host:

```sh
VERSION=0.1.34-local
arch="$(uname -m)"
dmg="dist/Jira_Desk-${VERSION}-${arch}.dmg"
(cd dist && shasum -a 256 --check "$(basename "$dmg").sha256")
hdiutil imageinfo "$dmg" >/dev/null
mount_point="$(mktemp -d "${TMPDIR:-/tmp}/jira-desk-dmg-check.XXXXXXXX")"
attached=$(hdiutil attach -readonly -nobrowse -mountpoint "$mount_point" "$dmg" \
  | awk 'END { print $NF }')
test -x "$mount_point/Jira Desk.app/Contents/MacOS/jira-gpui"
test -L "$mount_point/Applications"
hdiutil detach "$attached" >/dev/null
rmdir "$mount_point"
```

The native macOS build validates the bundle layout, plist values, icon, and
code signature before creating the DMG. Ad-hoc signing is local validation,
not notarization or a public-release readiness claim.

## Native Shell application validation

Run Rust headless UI tests on macOS or Linux without opening a native window or
connecting to Jira:

```bash
cargo test-ui
cargo test-e2e
cargo test-e2e activity_read_opens_linked_issue
JIRA_NSH_TRACE=1 cargo test-e2e activity_read_opens_linked_issue -- --nocapture --test-threads=1
cargo test-all
```

The e2e target uses `nsh-engine` and `nsh-testing` 0.6.1 with synthetic
fixtures, isolated storage, and a stub network. It exercises both macOS and
Linux desktop environment profiles and makes no Jira requests or writes. See
the [UI testing guide](ui-automation.md) for listing tests, filters, manual
fixture previews, tracing, and offline mode. The [official NSH testing and
trace guide](https://nsh.dev/versions/v0.6.1/docs/testing-and-trace/) documents
the Rust headless APIs used here.

A manual fixture preview can inspect a native window on the current platform:

```bash
cargo run --locked -p jira-nsh --features ui-automation -- --fixture workspace
```

Headless test results and fixture previews do not validate platform rendering,
OS integrations, or distributable packages. Validate AppImage and DMG outputs
separately with the native build and inspection steps above.

## Manual native runtime checks

Fixture tests cover deterministic UI behavior without Jira. The following
checks need a real native runtime; checks that exercise Jira permissions or
remote data also need a test Jira account and are manual:

- On Linux Wayland, resize through compact and desktop content widths. Below
  760 px of workspace content, Issues, Updates, and Team should show one pane
  with Back navigation; above it they should expose their resizable list/detail
  split. At full window widths of 1,020 px and above, verify the navigation rail
  appears. Check idle title-bar controls, status filters, local search, refresh
  feedback, and visible identity labels.
- Create multiple local feed events for one issue through a test sync. Confirm
  they group newest first; Mark as read should update all events in that issue
  group without a Jira write. Verify unread/all filtering, timestamps with a
  local UTC offset, progressive activity detail, and mark-all-read. OS alert
  counts report acceptance by the desktop service, not guaranteed banners.
- With test Jira data, verify scope saving only persists after the refresh
  commits and a failed refresh restores the previous scope. Check team
  preference search by display name and membership refresh. Verify changelog
  field values use the old-to-new text and bounded page limits; changelog
  failure should leave sync successful with a generic update fallback.
- Test Jira authentication, permission-denied, expired-token, rate-limit, and
  reconnect outcomes on a real account. Confirm missing local credentials are
  distinguished from Jira 401/403 responses, errors omit credentials and raw
  server payloads, and automatic polling pauses on non-transient failures until
  a successful manual refresh.
- Exercise each supported Jira write through its separate confirmation:
  comment creation, assignee change, status transition, and watch/unwatch for
  the authenticated account. Confirm one dispatch per confirmation and no
  automatic retry. A definite rejection may be corrected; an uncertain result
  requires refresh before another attempt. These are real-Jira manual checks.
- For attachment media, verify an unambiguous image uses an authenticated
  thumbnail; unresolved Media Services UUIDs show only the labeled bounded
  allowlisted-attachment gallery; and ambiguous media never triggers an
  arbitrary URL read. Check 404 and unknown-MIME/bad-signature responses each
  permit at most one bounded original-content fallback. Authentication,
  transport, non-404 status, malformed MIME, empty and oversized responses do
  not fall back. Confirm image limits (8 MiB each, 16 references, 32 MiB
  aggregate), cancellation, stale-selection protection, redirect/origin
  rejection, and explicit-only file saving through the Linux XDG portal.
  Downloads must write only to the user-selected destination and never mutate
  Jira.
- With a fresh temporary `XDG_STATE_HOME`, inspect Linux `diagnostics.jsonl`
  after image fallback cases. Confirm safe fixed-schema categories, no Jira
  IDs, URLs, file names, user text, payloads or raw errors, 256 KiB active plus
  one backup rotation, directory mode `0700`, and log mode `0600`. Missing or
  unwritable logs must not prevent startup. The historical
  `gpui_decode_fallback` category name remains for compatibility with existing
  diagnostic records.
- On native macOS, verify native window behavior, keyring save/load, selected
  destination file picking, and data/log locations under
  `~/Library/Application Support/dev.jiradesk.JiraDesk` and
  `~/Library/Logs/dev.jiradesk.JiraDesk`. Freedesktop notifications, XDG
  portals, Linux registration, and Wayland controls do not apply.

Do not infer Wayland compositor behavior, real Jira permission handling, OS
notification display, or native integrations from a cross-build or fixture
run. The headless UI suite is local-only and should remain fixture-based; remote
permission/write checks are separate manual validation.

## Workspace validation

Run validation against the current tree; test totals vary as the project
evolves:

```bash
cargo fmt --all -- --check
cargo test-all
cargo clippy --workspace --lib --bins --locked -- -D warnings
git diff --check
```

AppImages and checksum files belong in the local/CI `dist/` output directory
and remain untracked source artifacts. Publish them through the release
workflow or an explicitly selected artifact store; do not add them to the
source commit.

## Remaining validation limits

The Linux artifact build, extraction checks, checksums, required desktop files,
and library inspection are automated. Broader host coverage is still needed
for GNOME, KDE, and wlroots compositor behavior; real Jira permission/account
combinations; notification-daemon delivery; FUSE execution on multiple
distributions; macOS runtime behavior; public OAuth release; and long-running
offline/reconnect behavior.

The application is session-oriented: polling runs only while the process is
alive, and the current API-token flow is not suitable for public distribution.
X11 and Windows remain unsupported. Linux AppImage and macOS DMG artifacts
must be built and validated natively on their respective hosts; one platform's
artifact does not validate the other.
