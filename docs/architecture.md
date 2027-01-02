# Architecture

Jira Desk has one supported desktop runtime: Native Shell (`apps/nsh`). The
dependency direction is inward: the shell adapts application contracts, while
domain and application crates do not depend on UI, HTTP, Tokio, or SQLite.

## Workspace layout

| Path | Responsibility |
| --- | --- |
| `apps/nsh` | Native Shell application, navigation, onboarding, issue workspace, settings, and platform integrations |
| `crates/domain` | Jira-independent identifiers, issues, comments, users, and update values |
| `crates/application` | Use cases, ports, cancellation, sync, detail/media loading, comments, and polling policy |
| `crates/jira` | Pure Jira JSON/JQL mapping and bounded request construction |
| `crates/jira-http` | Jira Cloud transport, pagination, cancellation, response limits, and safe error mapping |
| `crates/storage` | Worker-thread SQLite adapter, migrations, cache, membership, cursors, and local feed state |
| `crates/desktop-notifications` | Best-effort Freedesktop and macOS Notification Center delivery, diagnostics and activation |
| `packaging/appimage` | Linux x86_64 native Wayland AppImage build and inspection scripts |
| `packaging/macos` | Native DMG build and inspection for macOS 14+ on Apple silicon (arm64) |

Native Shell uses GTK 4 on Linux and AppKit on macOS. Linux supports native
Wayland controls, Freedesktop notifications, and XDG portals; macOS uses the
native keyring feature, native file picker, and data locations under
`~/Library/Application Support/dev.jiradesk.JiraDesk` and
`~/Library/Logs/dev.jiradesk.JiraDesk`. Linux X11 and Windows are unsupported.

## Runtime flow

```text
Native Shell application
  -> application services and ports
      -> Jira HTTP adapter       (remote reads/media plus confirmed bounded writes)
      -> SQLite storage adapter  (local cache and update state)
      -> Desktop notification adapter (Freedesktop or Notification Center)
```

Synchronous environment bootstrap validates configuration, constructs the Jira
client, and opens SQLite without claiming an authenticated user. During
workspace initialization, the existing client resolves the authenticated
`/myself` user; only then does the application create the account-scoped
workspace and load its cache before the first refresh. The sync coordinator
applies the user-editable JQL scope and a remote `(assignee OR watcher)` filter
for the authenticated account; the workspace trusts that user-set membership
and infers project labels from returned issue snapshots. A successful first
refresh is a quiet baseline. Later polls compare normalized snapshots and
persist deterministic update events. Issue lists follow Jira `updated_at`
newest first.

The live Native Shell root and platform options share the packaged
`dev.jiradesk.JiraDesk` identity. The shell owns window restoration, tray and
badge state, login preferences and activation. A `jiradesk://issue/ABC-123`
link supplies only an issue key to the workspace. A manual update check uses a
separate HTTPS client for GitHub release metadata with no Jira credentials,
redirects, retries or installation step.

## Workspace behavior

The issue list contains assigned-or-watched issues. Status categories and text
search are local intersections over the retained domain issue list; they do
not trigger Jira or SQLite requests. Status filtering is a multi-select: any
combination of To Do, In Progress, Done, and Uncategorized applies an OR
filter, while an empty selection means all statuses. In a live session,
**Find key** always performs a bounded, cancellable Jira lookup for a valid
key, including a cached key. Only local fixtures resolve keys from the
initial cache. The returned issue ID anchors selection and write completion
without changing sync membership.

Team uses a separate cache partition for configured assignees with status
category In Progress. With no members, Team returns an empty view and skips
remote refresh. Team configuration searches Jira by name or email. Only the
current session and query can publish results. Active matches keep Jira's
ordering even when the display name does not contain the search text.

Settings edits the JQL scope expression. The editor validates a nonblank
expression up to 2,000 bytes and rejects `ORDER BY`; Jira Desk appends
authenticated assigned-or-watched membership, incremental `updated` overlap,
and stable `ORDER BY updated DESC`. Saving switches to the scope-fingerprinted
user set and runs a refresh. The preference is atomically persisted only after
that refresh commits. A Jira or local-write failure rolls back the active scope
and reloads the previous membership; the editor retains the attempted text for
correction.

Selection can reuse a fresh in-memory detail snapshot by issue ID. A separate
cancellable detail request loads the description, all bounded comment pages
and attachment metadata. Remote key lookups bypass the ID cache.
The Jira adapter normalizes optional numeric or string `parentId` values to
comment ID strings. After pagination, the reader groups replies under their
parents, orders threads by most recent activity and shows replies oldest
first. Comments without a resolvable parent stay visible. Full comment bodies
remain in memory only. Local update metadata stores only a bounded display excerpt.
Description media is resolved conservatively: only a unique alt/filename
match, or the one-media/one-image case, can trigger an authenticated Jira
thumbnail read. Jira's documented REST surface does not provide a supported
conversion from an ADF Media Services UUID to an attachment ID, so exact
attachment mappings remain preferred. When no exact mapping exists, the mapper
retains at most 16 allowlisted image attachments as metadata-only fallback
candidates. The UI presents them in a clearly labeled bounded gallery and
never claims an ADF position for them. Each thumbnail is capped at 8 MiB, with
at most 16 references and 32 MiB aggregate per detail load. A thumbnail 404,
or the specific bounded unknown-MIME/unrecognized-signature
thumbnail-unavailable result, permits one bounded authenticated original
content fallback. Other errors remain errors. Cached attachment metadata must
remain an allowlisted image MIME. Authenticated thumbnail responses may use
`application/octet-stream` or Jira's `image/jpg`, but MIME preflight still
requires a strict payload byte signature before the Native Shell image element
chooses a format. Results are applied only when the selected issue and request
generation still match; detail and thumbnail bytes are memory-only.
Configured-origin, redirect, and size protections remain enforced, and
arbitrary Media Services URLs are never followed.

An explicit attachment download is a separate user action. It reads the
configured Jira origin with authentication, caps the response at 64 MiB, and
writes only to the destination selected through a platform-native picker. On
Linux, that picker is the XDG document portal; macOS uses its native file
picker. The local write runs in the background after selection; it is not
automatic, is not retried automatically, and does not mutate Jira.

Issue-scoped edit metadata is persisted in SQLite per site and stable issue
locator. The 24-hour cache covers available transitions and the initial
assignable-user list for an empty query. Every nonempty assignee search goes
to Jira for that issue and leaves the initial list intact. A successful
transition invalidates the cached choices.

When a sync has both cached and incoming snapshots for an issue whose
`updated_at` changed, it makes a bounded Jira Cloud bulk-changelog read (at
most 1,000 issue IDs per request). Each request is capped at eight cancellable
pages (at most 8,000 histories per issue-ID chunk) and bounded response bytes;
histories are restricted to `(old.updated_at, new.updated_at]`. Usable items
become bounded `FieldChanged` events with display-safe values, and
corresponding snapshot status/assignee/priority/due-date/summary/parent events
are deduplicated per issue. Changelog failures or unsupported gateways are
best-effort: sync still succeeds with one honest generic `IssueUpdated`
fallback for that issue.

For those same update-emitting snapshots, mention detection is read-only and
examines only the newest 100 comments. On both supported platforms, a direct
ADF mention of the authenticated account creates a stable, locally deduplicated
comment update event for the feed and qualifies for a desktop alert even
on a watcher-only issue. Ordinary desktop alerts are limited to assigned
issues. Mention detection starts after the quiet baseline.

The local update feed is derived from cache transitions. It is Jira Desk's
view of detected changes, not Jira's bell or inbox notification stream. Events
for the same issue are grouped into one ticket; marking the group read updates
every event locally. Feed navigation offers Unread and All filters, local
search, and multiple status categories. Generic activity without an exact
field uses compact fallback wording and progressive disclosure. Event
timestamps use the system's local timezone with an explicit UTC offset. Manual
refresh always produces one in-app summary, including when no new updates were
found. Desktop counts measure service acceptance. Banner display depends on
the OS and delivery failures do not fail sync.

The notification adapter retains up to 32 handles per session. A press on a
retained issue alert yields its associated issue ID to the running shell.
Test notifications have no issue target. The macOS test can request
authorization, while routine delivery only checks existing permission.

## Presentation boundaries

Native Shell owns navigation, responsive panes, table and feed presentation,
and platform window integration. Application state and domain values remain
toolkit-independent. Account IDs are stable typed identities for matching,
filtering, and local state; they are not UI labels. The presentation directory
resolves display names from the authenticated user catalog and issue/comment
metadata. Missing names use `Unknown user`, `Unknown author`, or `Unassigned`
rather than exposing opaque account IDs.

Issue descriptions and comments may arrive as Jira ADF. The adapter retains a
bounded, transport-neutral subset: paragraphs, headings, lists, code blocks,
quotes, panels, plain text marks, mentions, and validated HTTP(S) link marks.
Unsupported nodes become an explicit placeholder. The shell validates links
before opening them in the browser. Media references follow the resolution and
thumbnail bounds above; no arbitrary Media Services URL is treated as a
download target. Parser, renderer, and aggregate media bounds apply
independently so cached content cannot force unbounded rich-text work in the UI.

SQLite stores issue snapshots, including display metadata and rich descriptions.
Full details, comments and per-issue comment drafts stay in session memory.
Switching issues or sections preserves drafts and pending post state. Starting
a comment write invalidates the cached detail and older reads for that ID. An
uncertain result keeps another post blocked until a fresh detail read succeeds.
Reopening cached data or a failed refresh cannot release the guard.

The composer serializes confirmed plain text as one safe Jira ADF paragraph.
Replies use the same comment creation port with a numeric `parentId`. A
missing or mismatched parent in a reply receipt triggers the same refresh
guard as any other uncertain write.
Issue controls show the assignee, transition or watch change for confirmation.
Watch controls read and change only the authenticated account's watch state.

## Boundaries worth preserving

- Jira locators and account IDs are typed in application/domain contracts.
- HTTP status and transport details are mapped before reaching presentation.
- SQLite schema and migrations stay behind storage ports.
- UI state owns cancellation and stale-result guards, not transport code.
- Dedicated Jira write ports dispatch each explicitly confirmed comment,
  assignment, status transition or watch change for the signed-in user once.
  Automatic writes and retries, other edits, deletions and attachment
  mutations remain prohibited. Attachment reads are authenticated and
  bounded. The user selects each local download destination.
