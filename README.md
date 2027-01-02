# Jira Desk

Jira Desk is a focused Jira Cloud desktop client for keeping an authenticated
user's assigned or watched issues visible. It keeps a local cache, detects changes, and
shows a local update feed without turning Jira into a second system of record.

| Supported desktop | Package | Alerts | Desktop integration |
| --- | --- | --- | --- |
| macOS 14+ (Apple silicon, arm64) | DMG | Notification Center | Menu bar, Dock badge, login item |
| Linux x86_64 (native Wayland) | AppImage | Freedesktop | Desktop-dependent tray and launcher badge, XDG autostart |

Wayland compositors control window placement. X11 and Windows are unsupported.

## What it does

- Authenticates with a Jira Cloud site and derives the user from Jira's
  `/myself` endpoint; onboarding never asks for an account ID.
- Synchronizes the configured Jira scope across projects, returning issues
  assigned to or watched by the authenticated user. The default scope includes
  issues created in the last 365 days. Custom JQL filters keep their own date
  criteria.
- Infers the project label from returned issues; onboarding does not contain
  project-specific choices.
- Adapts from a single pane in narrow windows to a resizable desktop split.
- Filters status categories, keys and summaries locally as you type. In a live
  session, **Find key** queries Jira even if the issue is already cached.
- Open an Epic in **Issues** to see all direct children your account can view,
  regardless of your filters. Select a child to open it. Use **Find key** for
  Epics outside your sync scope.
- Tracks teammates' in-progress issues separately. Team and assignee searches
  query Jira, so typing can find people beyond the initial assignee list.
- Loads selected-issue descriptions, paginated comments, and attachment
  metadata lazily. The most recently active threads appear first, with replies
  in chronological order under each original comment. Rich Jira text is
  displayed through a safe subset. A
  description image is fetched only when its attachment reference resolves
  unambiguously (a unique alt/filename, or the one-media/one-image case), as a
  bounded authenticated thumbnail held in memory. If an ADF Media Services UUID
  cannot be converted through Jira's documented REST APIs, the renderer shows a
  clearly labeled, bounded gallery of remaining allowlisted Jira image
  attachments without claiming those candidates occupy the unresolved ADF
  position. Explicit attachment downloads use a user-selected destination and
  are separate from description rendering. Linux uses the XDG document portal;
  macOS uses its native file picker.
- Shows user display names in the interface while retaining stable Jira
  account IDs only for matching and local application state.
- Groups local activity by ticket. Marking one or all tickets read is local.
  Both platforms offer best-effort alerts for assigned issues and direct Jira
  mentions, including mentions on issues you only watch.
- Provides client-side Wayland title-bar controls on Linux and a local SQLite
  cache on both supported targets.
- Keeps bounded, privacy-safe image diagnostics in the local state directory;
  diagnostic setup and write failures never prevent startup, and logging is
  best-effort.

You can create a comment, change an assignee, apply an available status
transition or watch/unwatch an issue as the signed-in account. Jira Desk
sends each confirmed change once and requires a refresh after an uncertain
result. Other edits, issue deletion and attachment mutations are unsupported.

Choose **Reply** on the original comment to join a thread. Check the target
and text before confirming. Drafts stay in memory per issue when you switch
views. If a post's outcome is unclear, refresh the issue and check whether
your comment appeared before confirming another attempt.

## Desktop controls

- Press **⌘K** on macOS or **Ctrl+K** on Linux to search cached issues, change
  sections or refresh. Open a registered link such as `jiradesk://issue/ABC-123`
  to look up a key on the connected site.
- In **Settings → Desktop notifications**, choose **Send test notification**.
  On macOS this can request permission. Click a recent issue alert while Jira
  Desk is running to open its issue where the desktop supports activation.
- In **Settings → Desktop**, opt into background operation or launch at login.
  **Check for updates** compares the installed version with GitHub's latest
  public release. Use **View releases on GitHub** to download a release manually.

See [desktop setup and troubleshooting](docs/operations.md#desktop-integration)
for platform limits and notification diagnostics.

## Media and diagnostics

Media reads do not mutate Jira. Description thumbnails are limited to 8 MiB
each, 16 references, and 32 MiB aggregate, with no arbitrary Media Services
URLs, redirects, or persistence. A thumbnail 404, or the specific bounded
unknown-MIME/unrecognized-signature thumbnail-unavailable result, may fall back
once to bounded authenticated original content. Non-404 status, authentication,
transport, malformed-MIME, empty, oversize, and other thumbnail errors do not.
Cached attachment metadata must remain an allowlisted image MIME; authenticated
thumbnail responses may use `application/octet-stream` or Jira's `image/jpg`,
but the payload must carry a strict image signature before the renderer chooses the decoder. Origin,
redirect, and size protections remain enforced. An explicit attachment download
is limited to 64 MiB, reads only from the configured authenticated Jira origin,
writes in the background only after the user selects a destination, and never
starts automatically or retries itself.

The Native Shell application supplies its platform identity at startup. On
Linux, the shipped GTK 4 backend targets Wayland; X11 remains unsupported. Image
diagnostics use only safe structured enums and integers, rotate within 256 KiB
plus one backup, and exclude credentials, URLs, Jira identifiers, user content,
payloads, and raw errors.

## Prerequisites

- Linux x86_64 with a Wayland compositor and the build dependencies listed in
  [`packaging/appimage/README.md`](packaging/appimage/README.md), or
  macOS 14 or later on Apple silicon with the tools listed in
  [`packaging/macos/README.md`](packaging/macos/README.md).
- Rust 1.98.0, installed through [rustup](https://rustup.rs/) as pinned in
  `rust-toolchain.toml`.

## Preview the desktop without signing in

From the repository root, open a native window with synthetic data. The preview
uses no Jira credentials, makes no Jira requests and sends no changes.

```bash
cargo run --locked -p jira-nsh --features ui-automation -- --fixture workspace --fixture-data demo
```

Use the footer to switch datasets or replace `demo` with `worst` (long names
and text), `empty`, `one`, `large` (1,284 rows) or `wide` (long descriptions).
For an extra-wide window, use `--fixture workspace-wide` with `--fixture-data wide`.

### Desktop smoke check

Design primarily for windows at least 960 logical points wide. The main
window has a minimum width of 720 points. Use `--fixture workspace-compact`
to check the single-pane flow at that minimum. The detail pane keeps its
separate 320-point minimum.

1. Open **DESK-184** in **Demo** at the default 1360×800. Check that the
   sidebar, issue list and reader are visible together. Compare 1440×900 and
   1920×1080 in light and dark mode. Check 1366×768 for limited height.
2. Widen the list and resize the window. Check that Details moves below the
   description when space runs short and returns alongside it when space
   allows. The navigation rail appears at a window width of 1,020 points.
   Below 760 points of available workspace content, check the single-pane
   view and its Back action. The selected issue should survive resizing.
3. Open commands with **⌘K** on macOS or **Ctrl+K** on Linux. Use the mouse
   to visit Activity, Team tracker and Settings. Check keyboard focus, text
   wrapping and scrolling with **Worst case** and **1,284 rows**.

## Connect to a live Jira site

Only live use requires a Jira Cloud site and a scoped Atlassian API token.
Never commit, log or paste tokens into issue reports.

```bash
cargo run -p jira-nsh
```

On first launch, enter the Jira URL and Atlassian email, then create an **API
token with scopes** and select exactly these classic scopes:

```text
read:jira-user
read:jira-work
write:jira-work
```

Jira Desk discovers the Cloud ID automatically from the site URL, and Jira
permissions still apply. “Remember securely in system keyring” is enabled by
default; when selected, the URL, email, and token are stored only in the
system keyring after successful authentication. The macOS build uses its native
keyring feature. Uncheck it for a session-only login. See [operations and
security](docs/operations.md) for credential handling and local data.

## Development commands

[CI](.github/workflows/ci.yml) runs `cargo test --workspace --lib --locked`
on Ubuntu 24.04 for pull requests and pushes to `main`. This runs the
workspace library tests, including `jira-nsh`, with default features.
Pushes to `main` that change Cargo manifests, the lockfile, Cargo configuration,
the Rust toolchain or the AppImage Dockerfile also
[warm release caches](docs/release.md#warm-release-caches). This builds and
checks both desktop packages without uploading them or creating a release.

Publishing a GitHub release or prerelease starts the
[Release workflow](.github/workflows/release.yml), which builds and attaches
the desktop packages and checksums. You can also
[run it manually](docs/release.md#publish-a-github-release) to create a new
release. Tag pushes alone trigger no builds.

These commands cover additional local checks.

```bash
cargo fmt --all -- --check
cargo test-ui    # Native Shell package tests, including e2e
cargo test-e2e   # Cross-screen journeys with macOS and Linux profiles
cargo test-all   # All workspace targets, including UI tests
cargo clippy --workspace --lib --bins --locked -- -D warnings
```

The headless UI tests run locally with isolated fixtures. Check native rendering
separately in the preview. See the [UI testing guide](docs/ui-automation.md)
for focused tests, traces and performance measurements.

For publishing instructions and validation coverage, see
[release and validation](docs/release.md),
[Linux packaging](packaging/appimage/README.md), and
[macOS packaging](packaging/macos/README.md). For system boundaries and data
flow, see [architecture](docs/architecture.md). The current roadmap is in
[the implementation plan](docs/implementation-plan.md).
