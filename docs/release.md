# Release and validation

## Automated tests

On pull requests and pushes to `main`, [CI](../.github/workflows/ci.yml)
runs `cargo test --workspace --lib --locked` in an Ubuntu 24.04 Docker image.
It tests all workspace libraries, including `jira-nsh`, with default features.
Cargo compiles only the test harnesses and their dependencies. CI skips the
desktop executable, packaging and publication. Headless UI tests run only locally.
The `ui-automation` feature enables their optional `nsh-testing` dependency.

The image supplies native test dependencies. GitHub Actions caches it as a
tarball keyed by the runner OS, architecture and [Dockerfile](../.github/ci/Dockerfile).
To refresh system packages, edit the Dockerfile, update its base image
digest or delete the image cache. On a cache miss, CI rebuilds the image
and saves a new tarball.

CI uses the runner's pinned Rust toolchain. A separate Cargo cache stores the
registry and test build output, keyed by the runner platform,
`rust-toolchain.toml` and `Cargo.lock`.

## Publish a GitHub release

In GitHub **Releases**, choose a target commit that contains the updated
[Release workflow](../.github/workflows/release.yml). Publishing a release
or prerelease starts the build automatically, including when you publish a
draft. Saving a draft, editing a release or pushing a tag skips the build.

Use a `vX.Y.Z` tag such as `v0.2.0`, with an optional suffix such as
`v0.2.0-rc.1`. A short tag like `v0.2` stays unchanged on GitHub and builds
as `0.2.0`. Prefer the full three-part tag for stable releases because
**Check for updates** requires all three numbers.

After both builds pass validation, the workflow attaches the Linux x86_64
AppImage, the macOS arm64 DMG and their two `.sha256` files to the published
release. It preserves the title, notes and prerelease status and never
overwrites conflicting assets.

To create a release manually, open **Actions → Release → Run workflow**,
select a branch and enter a tag such as `v0.2.0` or `v0.2.0-rc.1` in
`release_tag`. The run stops if a release already exists for that tag.
Otherwise it builds the tagged commit or, for a new tag, the selected
branch's commit when the run starts. It generates release notes and marks
suffixed tags as prereleases.

For Native Shell (`jira-nsh`), the [Linux job](../.github/workflows/linux-appimage.yml)
checks formatting, runs workspace tests and Clippy, and builds the x86_64
Wayland AppImage. It restores the Cargo test cache from `main` when available.
Both Linux jobs disable debug symbols for Cargo's development profile.

The [macOS job](../.github/workflows/macos-dmg.yml) runs release-mode app
tests on `macos-26` and builds a native arm64 DMG targeting macOS 14.0.
The tests and build use the same `JIRA_DESK_VERSION` so Cargo can reuse
dependencies compiled for the packaged version.
Both platforms retain the original executable name for compatibility.

Package versions omit the tag's leading `v`. The macOS plist keeps only
the numeric version.
Both packaging workflows and build scripts set `JIRA_DESK_VERSION` at compile
time for the manual release check. For `--skip-build`, compile with the same
version you will package. A binary built without this variable reports the
Cargo package version.

### Warm release caches

[Warm release caches](../.github/workflows/warm-release-caches.yml) runs
automatically on pushes to `main` that change `Cargo.lock`, a workspace or
member `Cargo.toml`, `.cargo/config.toml`, `rust-toolchain.toml` or
`.github/ci/AppImage.Dockerfile`. Pull requests and source-only pushes to
`main` run only the library tests.

The workflow builds and checks both desktop packages so future release tags
can reuse caches from `main`. It skips artifact uploads and creates no tag or
release. After cache eviction, open **Actions → Warm release caches → Run
workflow** and select `main` to repopulate the caches manually.

Linux releases cache a [separate Ubuntu 24.04 Docker image](../.github/ci/AppImage.Dockerfile)
for native build and packaging dependencies. The runner mounts Rust and
the verified AppImage tools separately. Older source revisions without this
Dockerfile build directly on the runner. macOS builds run natively on Apple
silicon. Both platforms key the release build cache by build environment,
Rust toolchain, lockfile, Cargo manifests and Cargo configuration. This
captures feature changes even when `Cargo.lock` stays the same. Cargo
checks source and version changes on each run.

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
checksum. The build stages the `jira-nsh` binary under the name specified
in the desktop entry to preserve existing registrations. See the packaging
README for commands to inspect the AppImage without FUSE.
The Linux release job provides a compatibility launcher for Ubuntu 24.04's
ImageMagick 6.

## Supported macOS artifact

The DMG requires macOS 14 or later on Apple silicon (arm64). Build it in
a native arm64 shell using the instructions in
[`packaging/macos/README.md`](../packaging/macos/README.md):

```sh
VERSION=0.1.34-local packaging/macos/build-dmg.sh
```

The script requires `uname -m` and `lipo -archs target/release/jira-nsh` to
report only `arm64`, including with `--skip-build`. It builds and validates a
signed `Jira Desk.app` and writes a compressed read-only DMG and its SHA-256
checksum under `dist/`. The bundle ID, bundle name, local state paths and
executable basename remain compatible with existing installations.

To inspect a DMG on its native macOS build host:

```sh
VERSION=0.1.34-local
dmg="dist/Jira_Desk-${VERSION}-arm64.dmg"
(cd dist && shasum -a 256 --check "$(basename "$dmg").sha256")
hdiutil imageinfo "$dmg" >/dev/null
mount_point="$(mktemp -d "${TMPDIR:-/tmp}/jira-desk-dmg-check.XXXXXXXX")"
attached=$(hdiutil attach -readonly -nobrowse -mountpoint "$mount_point" "$dmg" \
  | awk '/^\/dev\// { device=$1 } END { print device }')
contents="$mount_point/Jira Desk.app/Contents"
executable=$(plutil -extract CFBundleExecutable raw -o - "$contents/Info.plist")
test -n "$executable" && test -x "$contents/MacOS/$executable"
test "$(lipo -archs "$contents/MacOS/$executable")" = arm64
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

The e2e target uses `nsh-engine` and `nsh-testing` 0.12.0 with synthetic
fixtures, isolated storage, and a stub network. It exercises both macOS and
Linux desktop environment profiles and makes no Jira requests or writes. See
the [UI testing guide](ui-automation.md) for listing tests, filters, manual
fixture previews, tracing, and offline mode. The [official NSH testing and
trace guide](https://nsh.dev/docs/testing-and-trace/) documents the Rust
headless APIs used here.

For UI changes, compare [native screenshots](ui-automation.md#native-screenshots)
with the original local references on the same desktop. Use the CLI version
pinned in the guide and review any rendering differences after framework upgrades.

A manual fixture preview can inspect a native window on the current platform:

```bash
cargo run --locked -p jira-nsh --features ui-automation -- --fixture workspace
```

Use isolated fixtures to simulate uncertain comment outcomes and failed
refreshes. Verify the draft and retry guard survive navigation and cached
detail reopening without sending a second comment.

Headless test results and fixture previews do not validate platform rendering,
OS integrations, or distributable packages. Validate AppImage and DMG outputs
separately with the native build and inspection steps above.

## Manual native runtime checks

Use the installed app on each supported desktop for these manual checks.
Record the OS, architecture, desktop environment and observed results. Checks
involving remote Jira data or permissions require a test account.

- Relaunch the app and open `jiradesk://issue/ABC-123` with a valid test key
  as described in [desktop integration](operations.md#desktop-integration).
  Check both cold and running launches, reuse of the main window and rejection
  of links with extra path or query components.
- Verify window size, sidebar, pane widths and appearance after restart. Check
  position on macOS only. Exercise the menu bar or tray, unread issue badge
  where supported, close with background operation off and on, reopen and quit.
  On Linux without a usable tray, closing should initiate a normal quit.
- Enable and disable launch at login. Check macOS Login Items approval and
  verify the Linux XDG autostart entry points to the stable AppImage path.
  In **Settings → Desktop**, compare the installed version with the package,
  run **Check for updates** and open GitHub releases. Confirm installation
  remains manual.
- Use **Send test notification** on each platform. Check macOS permission
  handling and Linux daemon availability. Separately click a recent issue
  alert while the app is running and verify the issue opens where supported.
  Check actual banner display separately from service acceptance.
- On Linux Wayland, resize through compact and desktop content widths. Below
  760 px of workspace content, Issues, Activity and Team should show one pane
  with Back navigation. At 760 px or wider, check the resizable list/detail
  split. At full window widths of 1,020 px and above, verify the navigation rail
  appears. Check idle title-bar controls, status filters, local search, refresh
  feedback, and visible identity labels.
- Create multiple local feed events for one issue through a test sync. Confirm
  they group newest first; Mark as read should update all events in that issue
  group without a Jira write. Verify unread/all filtering, timestamps with a
  local UTC offset, progressive activity detail, and mark-all-read. OS alert
  counts report acceptance by the desktop service, not guaranteed banners.
- With test Jira data, verify scope saving only persists after the refresh
  commits and a failed refresh restores the previous scope. Search Team by
  name and email and verify a late response cannot replace a newer query.
  Check an empty Team and search for an eligible assignee outside the initial
  list. Check changelog values and page limits. A changelog failure should
  leave sync successful with a generic update fallback.
- Test Jira authentication, permission-denied, expired-token, rate-limit, and
  reconnect outcomes on a real account. Confirm missing local credentials are
  distinguished from Jira 401/403 responses, errors omit credentials and raw
  server payloads, and automatic polling pauses on non-transient failures until
  a successful manual refresh.
- Exercise each supported Jira write through its separate confirmation:
  comment creation, assignee change, status transition, and watch/unwatch for
  the authenticated account. Confirm one dispatch per confirmation and no
  automatic retry. A definite rejection may be corrected; an uncertain result
  requires refresh before another attempt. Check comment completion on an
  issue opened with **Find key**.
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
  unwritable logs must not prevent startup. Confirm that image decode
  fallbacks still use the same category name as earlier diagnostic records.
- On native macOS, verify native window behavior, keyring save/load, selected
  destination file picking, and data/log locations under
  `~/Library/Application Support/dev.jiradesk.JiraDesk` and
  `~/Library/Logs/dev.jiradesk.JiraDesk`.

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

Keep AppImages, DMGs and their checksums in `dist/` and out of source control.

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
