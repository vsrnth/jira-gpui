# UI component audit (historical)

This audit records component decisions for the retired desktop shell on Linux
x86_64 Wayland and native macOS arm64/x86_64. It does not prescribe controls
for Native Shell. The audit prioritized semantics, keyboard navigation, and
accessibility when deciding whether to replace custom controls.

## Current baseline

The shell already uses or intentionally composes on both supported platforms:

- `Root`, `TitleBar`, and `Resizable` for the application frame and list/detail
  split;
- `Input` and `Combobox` for onboarding, local search, and status filters;
- `Notification` for in-app refresh/comment outcomes; on Linux, Freedesktop
  alerts remain independent, while the adapter/test is unavailable on macOS;
- the registered asset bundle for TitleBar controls and semantic icons,
  keeping minimize/maximize/close controls visible at rest and emphasizing
  them on hover;
- custom ADF rendering, responsive mobile navigation, and the existing detail
  presentation where domain-specific semantics matter.

The current batch adds the low-risk primitives that remove duplicated state or
make existing interaction state visible: `Spinner`, component scrollbars,
`Button`, and explicit `aria`/accessibility labels and states. A loading button
must expose disabled/loading semantics, and scrollbars must not change the
bounded list/detail ownership model.

## Prioritized follow-up

### P1

- `DescriptionList`: use for stable issue metadata rows when its label/value
  semantics preserve responsive wrapping and display-name-only identity rules.
- `AlertDialog`: use for destructive-looking or consequential confirmations,
  especially explicit attachment download destination/cancel/error flows and
  confirmed comment creation, only where focus trapping and keyboard dismissal
  are correct.
- `SidebarMenu`: use if the current responsive navigation rail gains more
  destinations; retain the current mobile back-navigation semantics.

### P2

- `Tag`/`Badge`: consider for status, issue type, and priority only after color,
  contrast, and text semantics remain sufficient without relying on color.
- List virtualization: profile the issue list first. Introduce virtualization
  only if measurement shows a real performance problem; preserve keyboard
  focus, selection, bounded stale-result behavior, and scrollbar semantics.

## Explicitly rejected for now

- `DataTable`: the issue list has row selection and responsive detail ownership,
  not table headers/cell navigation. Reconsider only with real tabular
  semantics and a demonstrated need.
- `Tabs`: Issues and Updates are navigation destinations, not panels that share
  a tabbed detail context. Reconsider only when separate panels need tab
  keyboard semantics.
- `Avatar`: the product intentionally renders display names and safe fallback
  labels, not remote avatar URLs. Reconsider only with a real identity,
  privacy, and image-loading requirement.

## Version and toolchain constraints

The retired shell used a single UI toolkit (`0.7.0` dependency constraint).
The lockfile kept the base layer, components, and assets on one compatible
release line from the same source. The components worked with Rust 1.95
without an upgrade to Rust 1.97.1. Upgrades required native support on
Linux Wayland and macOS and a fresh release smoke test on each platform.

Linux smoke includes media cancellation, XDG portal download,
and independent Freedesktop alert checks; macOS smoke uses its native file
picker and does not require the unavailable Freedesktop adapter/test. The media
smoke should include an unresolved ADF Media Services UUID,
the bounded labeled fallback gallery, thumbnail-404 and precise unknown-MIME/
unrecognized-signature thumbnail-unavailable original-content fallback, and
byte-signature format selection after MIME allowlists. OS alerts remain
unchanged.
