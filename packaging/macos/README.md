# Jira Desk macOS DMG packaging

Jira Desk supports macOS 14 or later on Apple silicon (arm64) only.
The packaging script builds the DMG natively and leaves credentials,
preferences, Jira data and cache files out of the application.

## Prerequisites

- An Apple silicon Mac running macOS 14 or later with the repository's
  Rust toolchain. Run the script in a native shell where `uname -m` prints
  `arm64`.
- The system `lipo`, `sips`, `iconutil`, `codesign`, `hdiutil`, `plutil`, and
  `shasum` commands.

## Local build

From the repository root, the default command builds the release binary,
creates `Jira Desk.app`, renders `assets/app-icon/dev.jiradesk.JiraDesk.svg`
into `JiraDesk.icns`, ad-hoc signs the app, and creates a compressed read-only
DMG containing the app and an `Applications` shortcut:

```sh
VERSION=0.1.34-local packaging/macos/build-dmg.sh
```

The script requires `lipo -archs target/release/jira-nsh` to print only
`arm64`, including with `--skip-build`. Use an existing binary only if it
was built with `JIRA_DESK_VERSION` set to the version you will package.
The script stages it under the name specified by `CFBundleExecutable` in
the app's `Info.plist`.

```sh
VERSION=0.1.34-local packaging/macos/build-dmg.sh --skip-build
```

Ad-hoc signing is the default. An explicit local or Developer ID identity can
be selected with `CODESIGN_IDENTITY`:

```sh
CODESIGN_IDENTITY='Developer ID Application: Example (TEAMID)' \
VERSION=0.1.34-local packaging/macos/build-dmg.sh
```

`VERSION` defaults to `0.1.0`, accepts only letters, numbers, `.`, `_`, and `-`,
and is used for artifact naming. The macOS plist fields
`CFBundleShortVersionString` and `CFBundleVersion` use a separate numeric,
dot-separated version with one to three components. By default, the script
derives that value by removing the suffix beginning at the first `-`, so
`VERSION=0.1.34-local` produces `0.1.34` in both plist fields. Set
`BUNDLE_VERSION` to override the derived value; it must match the same format.
If the portion of `VERSION` before the first `-` is not numeric, an override is
required:

```sh
VERSION=0.1.34-local BUNDLE_VERSION=0.1.34 packaging/macos/build-dmg.sh
```

The script refuses an existing `dist/` symlink or non-directory and never
overwrites an existing DMG or checksum. Outputs are:

```text
dist/Jira_Desk-${VERSION}-arm64.dmg
dist/Jira_Desk-${VERSION}-arm64.dmg.sha256
```

## Validation

The build validates the bundle layout, generated property list values, icon,
and codesign signature before invoking `hdiutil`.

The `hdiutil create` step retries only when its captured diagnostic contains
the exact `Resource busy` text, with at most three total attempts. Before each
retry it removes only the partial temporary DMG at the requested output path;
the captured diagnostics from every attempt remain visible, and other
`hdiutil` failures are returned immediately. Run the focused local regression
coverage with:

```sh
sh packaging/macos/tests/test-build-dmg.sh
```

Afterward, verify the checksum and inspect the read-only DMG without launching
the app:

```sh
VERSION=0.1.34-local
dmg="dist/Jira_Desk-${VERSION}-arm64.dmg"
(cd dist && shasum -a 256 --check "$(basename "$dmg").sha256")
hdiutil imageinfo "$dmg" >/dev/null
mount_point="$(mktemp -d "${TMPDIR:-/tmp}/jira-desk-dmg-check.XXXXXXXX")"
attached=$(hdiutil attach -readonly -nobrowse -mountpoint "$mount_point" "$dmg" \
  | awk '/^\/dev\// { device=$1 } END { print device }')
contents="$mount_point/Jira Desk.app/Contents"
test -d "$contents/MacOS"
executable=$(plutil -extract CFBundleExecutable raw -o - "$contents/Info.plist")
test -n "$executable" && test -x "$contents/MacOS/$executable"
test "$(lipo -archs "$contents/MacOS/$executable")" = arm64
test -L "$mount_point/Applications"
hdiutil detach "$attached" >/dev/null
rmdir "$mount_point"
```

Remove the output DMG and checksum before rebuilding the same version. Keep
both files out of source control. The
[Release workflow](../../docs/release.md#publish-a-github-release) publishes
the arm64 DMG and its SHA-256 checksum.
