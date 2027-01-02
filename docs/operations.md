# Operations, onboarding, and security

## Interactive onboarding

The first-run form asks for exactly three values:

1. Jira Cloud URL.
2. Atlassian account email.
3. A scoped Atlassian API token.

The token must include exactly these classic Jira scopes:

```text
read:jira-user
read:jira-work
write:jira-work
```

Jira Desk discovers the site's Cloud ID through the unauthenticated
`/_edge/tenant_info` endpoint; the user does not need to enter or discover it.

Jira Desk trims the snapshots before constructing the session, validates the
credentials through Jira's authenticated `/myself` endpoint, and derives the
account ID and display name from that response. It never asks the user to
discover or enter an account ID. Missing local email/token input is reported
separately from remote `401 Unauthorized` and `403 Forbidden` failures.

The token input control is dropped before asynchronous connection work starts.
When `Remember securely in system keyring` is enabled (the default), the
validated URL, email, and scoped token are saved in the system keyring after a
successful connection. With that option disabled, they remain in memory for
the session only. Credentials are never written to SQLite, preferences, or
logs. Error messages are safe and actionable without echoing credentials.

## Environment startup

For internal development, startup can use this all-or-none set:

```text
JIRA_BASE_URL=https://your-site.atlassian.net
JIRA_CLOUD_ID=your-atlassian-cloud-id
JIRA_SITE_ID=your-site-cache-partition-id
JIRA_EMAIL=you@example.com
JIRA_API_TOKEN=your-scoped-api-token
```

The all-or-none tuple is `(JIRA_BASE_URL, JIRA_CLOUD_ID, JIRA_SITE_ID,
JIRA_EMAIL, JIRA_API_TOKEN)`. All five variables are required together;
`JIRA_SITE_ID` is the local
application/cache partition and is separate from `JIRA_CLOUD_ID`, which routes
authenticated requests through Atlassian's API gateway. No project is fixed
during onboarding. `JIRA_ASSIGNEE_ACCOUNT_IDS` is not required and is not
treated as authenticated identity. Environment bootstrap constructs the client
and opens SQLite but does not set an authenticated user.
Dashboard initialization resolves `/myself` through that client, then creates
the authenticated assigned-or-watched workspace and loads its scoped cache
before enabling the view.

The default scope includes bugs, stories, tasks and sub-tasks created in the
last 365 days (`createdDate >= "-365d"`). It excludes the statuses `Canceled`,
`rejected` and `Cancelled`. The window rolls forward each day, including
across New Year. Custom JQL replaces the default scope and keeps any date
criteria you specify, including `startOfYear()`. The adapter accepts a
validated, trimmed expression up to 2,000 bytes and reserves `ORDER BY` for
stable pagination. Scope changes use a fingerprinted user-set and start a
quiet baseline with a separate sync cursor.

The Settings surface is available only after a live Jira workspace is ready.
It stores the exact normalized default as `null` and custom scopes as trimmed
text in the private atomic `preferences.json` file. Missing, unreadable, or
invalid preferences fall back to the documented default with a safe warning;
they never block Jira startup. `Save and refresh` validates locally, switches
to the scope-specific cache partition, waits for a successful Jira sync commit,
then saves the preference. Jira rejection or a local persistence failure rolls
back to the previous scope and preference without applying the new cache to the
dashboard. The editor keeps the failed expression visible for correction.

This scoped API-token path is for internal development and local testing. Public
distribution still needs Atlassian OAuth 2.0 3LO with scoped, revocable
credentials and product-specific credential lifecycle and revocation controls.
Jira Desk does not erase or modify the process environment, so callers remain
responsible for its exposure.

## Local data and sync

On Linux, the SQLite database is stored at
`$XDG_DATA_HOME/jira-desk/jira-desk.sqlite3` when `XDG_DATA_HOME` is a
non-empty absolute path, otherwise at
`$HOME/.local/share/jira-desk/jira-desk.sqlite3`. On macOS, it defaults to
`~/Library/Application Support/dev.jiradesk.JiraDesk/jira-desk.sqlite3`. On
either supported platform, an explicit non-empty absolute `XDG_DATA_HOME`
override takes precedence over the platform default; relative roots are
rejected. The application directory is created with mode `0700` and a new
database with mode `0600`. Credentials and raw Jira transport payloads are not
stored.

The first successful refresh writes a quiet baseline. Manual refresh performs
full reconciliation; automatic polling is incremental with a five-minute
overlap and bounded backoff. Offline/upstream failures back off from 30 seconds
to 15 minutes. Rate limits honor a clamped `Retry-After` from 30 seconds to
one hour. Authentication, authorization, invalid-input, not-found, storage,
notification, and unknown-outcome failures pause automatic polling until a
successful manual refresh restarts it.

Cancellation is propagated through Jira pagination, detail loading, and exact
key lookup. A failed remote refresh leaves the last committed cache available.

Remote membership uses `(assignee OR watcher)` for the authenticated account.
The cache trusts that user-set membership so watched issues remain visible.
Issues appear in order of latest update. Comment threads with the latest
activity appear first, with replies oldest first. If Jira omits a parent
or its link, the comment remains visible. Syncs after the quiet baseline
check the newest 100 comments on changed issues for direct ADF mentions of
your account. Activity stores a bounded excerpt and groups updates by issue.
Marking one issue or all updates read changes only local state.

## Finding issues and people

- **Issues** filters cached keys and summaries by text and selected status
  categories. Clear the categories to include all statuses. Enter a complete
  key and choose **Find key** to query Jira even for a cached issue. The lookup
  leaves your sync scope unchanged. Local fixtures search only their own data.
- In **Settings → Team tracker**, enter a name or email, choose **Search Jira**,
  then **Add** and **Save team**. Jira can match an email even when only a
  display name is shown. Editing the query discards older results. Team has its
  own cache of in-progress issues assigned to those people. With no members,
  Team is empty and its refresh makes no Jira request.
- In the issue's assignee picker, search by name or email to query Jira for
  people eligible for that issue. Only an empty search uses the initial
  candidate list, which can be cached for 24 hours. Search results depend on
  Jira permissions and visibility. Picking someone still requires confirmation.

## Image diagnostics

Image decode and rendering diagnostics are best-effort. On Linux, they are
written as JSON Lines to `$XDG_STATE_HOME/jira-desk/diagnostics.jsonl` when
`XDG_STATE_HOME` is a non-empty absolute path, otherwise to
`$HOME/.local/state/jira-desk/diagnostics.jsonl`. On macOS, they default to
`~/Library/Logs/dev.jiradesk.JiraDesk/diagnostics.jsonl`. On either supported
platform, an explicit non-empty absolute `XDG_STATE_HOME` override takes
precedence over the platform default; relative roots are rejected. The state
or log directory is mode `0700`; the active log and its single backup are mode
`0600`. Rotation keeps at most 256 KiB in the active file plus one 256 KiB
backup. A missing, unreadable, or unwritable diagnostics log must not prevent
the application from starting or serving Jira data; diagnostic setup and write
failures are isolated from normal Jira operation.

Each record contains only structured safe enums and integers describing the
diagnostic stage, outcome, bounded image limits, and decode/fallback category.
Diagnostics never include tokens or `Authorization`, URLs or hosts, issue or
attachment IDs, filenames or alt text, descriptions or comments, response
bodies or raw bytes, or raw error text. Image decode fallbacks retain their
original category name for compatibility with existing diagnostic records.

## Identity and rich content

Jira account IDs are retained internally because they are the stable keys used
for assignment, filtering, and update-event matching. The UI uses display names
from `/myself`, the authenticated user catalog, and embedded issue/comment
metadata. An unknown identity is shown as `Unknown user` or `Unknown author`,
and an empty assignment as `Unassigned`; an account ID is never used as a
display fallback.

Issue descriptions and comment bodies may be Jira ADF. Jira Desk accepts a
bounded safe subset of paragraphs, headings, lists, code blocks, quotes, panels,
text marks, and mentions. Unsupported nodes show a placeholder. You can open
validated HTTP(S) links in the browser. Description media is resolved only
when its attachment reference is unambiguous: a unique alt/filename match, or
the one-media/one-image case. Jira's documented REST APIs do not support
converting an ADF Media Services UUID into an attachment ID, so exact mappings
are always preferred. If a mapping remains unresolved, the UI shows a clearly
labeled, bounded gallery of remaining allowlisted Jira image attachments
without claiming ADF placement. Thumbnails are authenticated reads from the
configured Jira origin, capped at 8 MiB each, 16 references, and 32 MiB
aggregate; a 404, or the specific bounded unknown-MIME/unrecognized-signature
thumbnail-unavailable result, permits one bounded authenticated original-content
fallback. Authentication, transport, non-404 status, malformed-MIME, empty,
oversize, and other thumbnail errors do not fall back. Cached attachment metadata
must remain an allowlisted image MIME. Authenticated thumbnail responses may
report `application/octet-stream` or Jira's `image/jpg`; the response is still
preflighted and the payload must carry a strict image signature before selecting
the Native Shell image format. Configured
origin, redirect, and size protections remain enforced. Arbitrary Media
Services URLs and redirects are never followed. Thumbnail bytes are memory-only
and are not written to SQLite or another automatic cache.

An attachment download is explicit and separate from description rendering.
It reads the configured authenticated Jira origin, rejects redirect behavior,
and caps the original content at 64 MiB. On Linux, the user selects the
destination via the XDG document portal; on macOS, the native file picker is
used. Only then does a background local write begin. Cancel or success is
reported to the UI, no automatic download or retry is performed, and no Jira
attachment or issue mutation occurs. The remote Jira state and the local
destination are intentionally separate.

Issue snapshots, including display metadata and rich descriptions, are retained
in the local SQLite cache. Selected issue details and comments are fetched
remotely and held in memory; comment bodies are not persisted across restart.

## Desktop integration

The main window has a minimum width of 720 logical points in both live and
preview modes. The primary design target is 960 points or wider. Individual
panes have separate limits, including a 320-point minimum for the detail pane.

At a window width of 1,020 points or more, Jira Desk adds a navigation rail.
The workspace measures the remaining content width separately. Below 760
points of content, it shows one pane at a time with a Back action. At 760
points or more, it shows a resizable list/detail split.

Choose a theme in **Settings → Appearance**. Jira Desk remembers the theme,
sidebar state, pane widths and window size. macOS can restore window position.
On Wayland the compositor decides placement.

Tab to the issue list and use ↑, ↓, Home or End to move. In a single pane,
press Enter to open the selected issue. Use **Find / Select** to search or
select text across a description and comments, or **Open in window** for a
read-only snapshot. The issue toolbar lets you copy the key, summary or Jira URL.
Right-click a comment and choose **Copy comment** to copy its full text.
Select an image preview to zoom or pan the loaded image.

Reopening the installed app targets the running instance. To open an issue
on the connected Jira site, use `open 'jiradesk://issue/ABC-123'` on macOS or
`xdg-open 'jiradesk://issue/ABC-123'` on Linux. Replace the example with a
valid key. The link accepts no site, query, fragment or write action. Install
the macOS app or launch the AppImage once to register the scheme. Desktop
handler selection depends on the OS.

Use **Settings → Desktop** to manage startup, background operation and updates.

- **Keep Jira Desk running when I close the window** lets polling continue
  while hidden. Use **Show Jira Desk** in the menu bar or tray to return, or
  **Quit Jira Desk** to stop polling. On Linux, closing the window quits the
  app if no usable tray is available. Tray support and launcher badges
  vary by desktop. The badge counts distinct unread issues.
- **Launch Jira Desk at login** registers a login item on macOS or an XDG
  autostart entry on Linux. Approve the login item in system settings if
  prompted. If you move an AppImage, re-enable startup from its new location.
  Autostart uses the AppImage path, never its temporary mount.
- **Check for updates** contacts GitHub for the latest public release without
  sending Jira credentials. **View releases on GitHub** opens the project's
  releases page in your browser. Downloads and installation are manual.

### AppImage registration

On Linux, when started from an AppImage, startup also best-effort installs the
current launcher and icon for the current user before creating the Native Shell
window.
With an absolute `XDG_DATA_HOME`, the files are
`$XDG_DATA_HOME/applications/dev.jiradesk.JiraDesk.desktop` and
`$XDG_DATA_HOME/icons/hicolor/256x256/apps/dev.jiradesk.JiraDesk.png`, plus
the content-addressed
`$XDG_DATA_HOME/icons/hicolor/256x256/apps/dev.jiradesk.JiraDesk-<fingerprint>.png`;
otherwise the same paths are rooted at `$HOME/.local/share`. The desktop copy
contains the canonical absolute `APPIMAGE` path and is replaced atomically
when its contents change. The stable
`dev.jiradesk.JiraDesk.png` copy supports named notification lookup; the
generated per-user entry points to an absolute
`dev.jiradesk.JiraDesk-<fingerprint>.png` copy, making icon-content changes
produce a new GNOME Shell cache key. Older fingerprint variants are not
automatically deleted. Jira Desk leaves the icon cache and default URL
handler unchanged. When the desktop entry changes and the user applications
directory already contains `mimeinfo.cache`, Jira Desk tries to refresh it
with `update-desktop-database`. Registration failures do not block startup.
To remove this integration, delete the desktop entry, stable icon, and only the managed
app-ID-prefixed fingerprint variants in the exact icon directory; do not
broadly delete unrelated icons. This does not remove the AppImage or local
Jira data. Extracted AppDir runs without `APPIMAGE` do not register. On GNOME,
the registered `Name=Jira Desk` and installed icon are then used for Alt-Tab
and taskbar presentation instead of the raw `dev.jiradesk.JiraDesk` app ID.

### Desktop notifications

Both macOS Notification Center and Linux Freedesktop notifications cover
assigned issues and direct mentions, including mentions on watcher-only
issues. Click a recent issue notification while Jira Desk is running to open
the issue. This requires action support from the desktop service. Old alerts
can expire and clicks cannot be replayed across sessions.

Use **Settings → Desktop notifications → Send test notification**. On macOS,
the test can request permission. Routine alerts only check existing permission.
If denied, review Jira Desk in System Settings → Notifications. The test
contacts no Jira service, creates no feed event and opens no issue.

Settings reports a Linux daemon ID, a macOS process-local receipt or an error
category. The bounded `diagnostics.jsonl` log records the test start and result.
Service acceptance cannot guarantee a banner. Check desktop notification
settings if one is missing. Activity and in-app feedback remain available.

## Jira write policy

Jira Desk can create a comment, change an assignee, apply an available status
transition or watch/unwatch an issue for the signed-in account. Review the
issue and proposed change, then confirm. Each confirmation dispatches once.
There are no automatic Jira writes or retries, other edits, deletions,
worklogs or attachment mutations. Saving an attachment writes only to the
local destination you select.

The composer accepts nonblank plain text up to 10,000 Unicode scalar values
and 64 KiB UTF-8. Jira Desk sends the confirmed text as one Jira ADF paragraph.
Drafts stay in memory for each issue as you switch issues or sections. Use
**Review comment** to check the text before **Post comment**.

Choose **Reply** on the original comment or a reply to write directly
below it. **Review reply** shows who you’re answering and, for a child
comment, the original thread where Jira will post your reply. Verify
the destination and text before choosing **Post reply**.

Close the editor with **×** or press **Escape** while typing. In the
review dialog, **Escape** returns you to the editor. Choose **Resume draft**
to continue where you left off. Replies to different comments keep separate
drafts. To delete one, clear its text and close the editor. Quitting with
drafts prompts you to discard them or keep editing.

**If a post's outcome is unknown, Jira may already have saved it.** Jira Desk
keeps the draft and blocks another post until **Refresh issue** succeeds.
The block survives navigation, cached detail loads and failed refreshes.
Check the refreshed comments before confirming a new post. For uncertain
assignee or status changes, refresh the issue first. For a watch change,
reload watch status before deciding whether to try again.
