# Jira Desk AppImage packaging

This directory builds the supported Linux x86_64 Native Shell AppImage. The scaffold follows the [AppImage AppDir specification](https://docs.appimage.org/packaging-guide/manual.html) and uses [linuxdeploy](https://github.com/linuxdeploy/linuxdeploy) plus [appimagetool](https://github.com/AppImage/appimagetool). Linux uses Native Shell's GTK 4 backend; GTK 4.14 or newer is required to build. The supported desktop runtime is Wayland; X11 remains out of scope.

## Prerequisites

- A Linux x86_64 host with GTK 4.14 or newer development files (`libgtk-4-dev` on Ubuntu 24.04), Wayland development files, and the project build libraries.
- Rust and Cargo with the pinned repository toolchain (1.98.0) available.
- An ImageMagick-compatible `magick` command and `rsvg-convert` to render the AppImage root icon from SVG. On Ubuntu, install `imagemagick` and `librsvg2-bin`. The Linux release job supplies a compatibility launcher for ImageMagick 6 on Ubuntu 24.04.
- `curl`, `sha256sum`, `desktop-file-validate`, `xmllint`, `ldd`, `file`, `magick`, and `rsvg-convert` for the setup and validation commands below. On Debian/Ubuntu, these are provided by packages such as `curl`, `coreutils`, `desktop-file-utils`, `libxml2-utils`, `libc-bin`, `file`, `imagemagick`, and `librsvg2-bin`.
- Pinned, executable `linuxdeploy` and `appimagetool` paths supplied by the caller.
- Optional pinned AppImage runtime passed with `APPIMAGE_RUNTIME`.

The manual [Release workflow](../../docs/release.md#publish-a-github-release) pins the tools and runtime and verifies their SHA-256 checksums. Follow the same steps for local builds. The build script itself does not download tools or runtime files and does not bundle credentials, configuration, or the local cache. If `APPIMAGE_RUNTIME` is omitted, `appimagetool` may fetch its default runtime.

## Reproducible local build

Run these commands from the repository root. They put the pinned tools in a
fresh temporary directory and verify each download before making it
executable. The URLs and SHA-256 values are the official pins used by
`.github/workflows/linux-appimage.yml`:

```sh
set -eu

tool_dir="$(mktemp -d "${TMPDIR:-/tmp}/jira-desk-appimage-tools.XXXXXXXX")"
trap 'rm -rf -- "$tool_dir"' EXIT HUP INT TERM

download_and_verify() {
    url="$1"
    destination="$2"
    expected="$3"
    curl --proto '=https' --tlsv1.2 --fail --location --silent --show-error \
        "$url" --output "$destination"
    printf '%s  %s\n' "$expected" "$destination" | sha256sum --check --status
    chmod 755 "$destination"
}

download_and_verify \
    'https://github.com/linuxdeploy/linuxdeploy/releases/download/1-alpha-20251107-1/linuxdeploy-x86_64.AppImage' \
    "$tool_dir/linuxdeploy" \
    'c20cd71e3a4e3b80c3483cef793cda3f4e990aca14014d23c544ca3ce1270b4d'
download_and_verify \
    'https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage' \
    "$tool_dir/appimagetool" \
    'ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0'
download_and_verify \
    'https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64' \
    "$tool_dir/runtime-x86_64" \
    '2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d'

# Leave SKIP_BUILD unset for the normal build. Set SKIP_BUILD=1 only after
# building target/release/jira-nsh for this host and architecture.
build_args=''
if [ "${SKIP_BUILD:-0}" = 1 ]; then
    JIRA_DESK_VERSION=0.1.34-local cargo build --release --locked -p jira-nsh
    build_args='--skip-build'
fi
VERSION=0.1.34-local \
LINUXDEPLOY="$tool_dir/linuxdeploy" \
APPIMAGETOOL="$tool_dir/appimagetool" \
APPIMAGE_RUNTIME="$tool_dir/runtime-x86_64" \
packaging/appimage/build-appimage.sh ${build_args:+$build_args}
```

Keep this shell open while using `$tool_dir`; its cleanup trap removes only
that exact temporary directory when the shell exits. Set `SKIP_BUILD=1` before
running the block only to build the `jira-nsh` binary explicitly and select the
optional `--skip-build` path. The packaging script stages that release binary
under the name used by AppRun and the desktop entry. Use a fresh version for
each build. The script refuses to overwrite either an existing AppImage or
its adjacent checksum.

The output is `dist/Jira_Desk-${VERSION}-x86_64.AppImage` with an adjacent
SHA-256 checksum. The [release and validation snapshot](../../docs/release.md)
links back here for the build and inspection commands.

Local packages can differ from the published release because they use the
current host's libraries.

## Independent validation without FUSE

Run this block in a fresh shell from the repository root so its cleanup trap
does not replace the tool-download trap or leave the tool directory behind.
It checks the adjacent checksum, extracts the AppImage in a fresh
temporary directory, validates the packaged files and metadata, and inspects
the actual runtime dependencies. It does not execute the AppImage through
FUSE:

```sh
set -eu

repo_root="$(pwd -P)"
VERSION=0.1.34-local
appimage="$repo_root/dist/Jira_Desk-${VERSION}-x86_64.AppImage"
checksum="$appimage.sha256"
test -f "$appimage"
test -f "$checksum"
(cd "$(dirname "$appimage")" && sha256sum --check "$(basename "$checksum")")

extract_dir="$(mktemp -d "${TMPDIR:-/tmp}/jira-desk-appimage-extract.XXXXXXXX")"
trap 'rm -rf -- "$extract_dir"' EXIT HUP INT TERM
cd "$extract_dir"
"$appimage" --appimage-extract >/dev/null
appdir="$extract_dir/squashfs-root"

desktop="$appdir/usr/share/applications/dev.jiradesk.JiraDesk.desktop"
test -f "$desktop"
desktop-file-validate "$desktop"
executable=$(sed -n 's/^Exec=\([[:alnum:]_-]*\) %u$/\1/p' "$desktop")
test -n "$executable"
test -x "$appdir/usr/bin/$executable"
test -f "$appdir/usr/share/metainfo/dev.jiradesk.JiraDesk.metainfo.xml"
test -f "$appdir/usr/share/licenses/$executable/LICENSE"
test -f "$appdir/dev.jiradesk.JiraDesk.png"
test -f "$appdir/usr/lib/libxkbcommon.so.0"
test -e "$appdir/.DirIcon"

xmllint --noout \
    "$appdir/usr/share/metainfo/dev.jiradesk.JiraDesk.metainfo.xml"
file "$appdir/dev.jiradesk.JiraDesk.png"
magick identify -format '%m %wx%h\n' "$appdir/dev.jiradesk.JiraDesk.png"
test "$(magick identify -format '%wx%h' "$appdir/dev.jiradesk.JiraDesk.png")" = '256x256'

ldd_status=0
if ldd_output=$(
    LD_LIBRARY_PATH="$appdir/usr/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" \
        ldd "$appdir/usr/bin/$executable" 2>&1
); then
    :
else
    ldd_status=$?
fi
printf '%s\n' "$ldd_output"
test "$ldd_status" -eq 0
if ! printf '%s\n' "$ldd_output" | grep -F \
    "libxkbcommon.so.0 => $appdir/usr/lib/libxkbcommon.so.0" >/dev/null; then
    echo 'libxkbcommon.so.0 was not resolved from the extracted AppDir' >&2
    exit 1
fi
if printf '%s\n' "$ldd_output" | grep -F 'not found' >/dev/null; then
    echo 'Packaged binary has an unresolved shared-library dependency' >&2
    exit 1
fi
cd "$repo_root"
dependencies="$(cargo tree --locked -p jira-nsh --target x86_64-unknown-linux-gnu \
    -e normal --depth 1 --prefix none)"
if ! printf '%s\n' "$dependencies" | grep '^nsh-platform-linux ' >/dev/null; then
    echo 'Native Shell Linux backend must be enabled' >&2
    exit 1
fi
pkg-config --atleast-version=4.14 gtk4
```

The cleanup trap only removes the exact temporary directory created by that
snippet. The AppImage and checksum in `dist/` are left in place for review.

The build renders the source SVG into a 256×256 PNG before calling linuxdeploy. This keeps the root `.DirIcon` compliant with the AppImage specification and avoids generic file icons in file managers that do not load an SVG root icon. The desktop file, icon name, and Native Shell `app_id` are all `dev.jiradesk.JiraDesk`.

### Per-user desktop registration

When launched as an AppImage, the application performs best-effort per-user
desktop registration before creating the Native Shell window. The AppImage runtime's
`APPIMAGE` variable supplies the current launcher path; it is canonicalized
and written as the desktop entry's `Exec` value. Extracted AppDirs and other
runs without an absolute `APPIMAGE` path skip registration.

Each launch refreshes the stable named icon and content-addressed icon
and atomically replaces the desktop entry when its contents change.
An absolute `XDG_DATA_HOME` gives these paths.

```text
$XDG_DATA_HOME/applications/dev.jiradesk.JiraDesk.desktop
$XDG_DATA_HOME/icons/hicolor/256x256/apps/dev.jiradesk.JiraDesk.png
$XDG_DATA_HOME/icons/hicolor/256x256/apps/dev.jiradesk.JiraDesk-<fingerprint>.png
```

Otherwise the fallback is `$HOME/.local/share` with the same relative paths.
The stable `dev.jiradesk.JiraDesk.png` copy supports named notification-icon
lookup. The generated desktop entry points to the absolute
content-addressed `dev.jiradesk.JiraDesk-<fingerprint>.png` path, so changing
icon content also changes GNOME Shell's cache key. Older fingerprint variants
are not deleted automatically. Jira Desk leaves the icon cache alone.

The embedded template's `Exec` field passes `%u` to the packaged executable.
The per-user copy keeps `%u` after the quoted AppImage path so the desktop can
forward a `jiradesk://issue/ABC-123` link. Both advertise `x-scheme-handler/jiradesk`.
When the desktop entry changes and the applications directory already
contains `mimeinfo.cache`, Jira Desk tries to refresh that cache with
`update-desktop-database`. It leaves the default handler unchanged.
Enabling launch at login creates an XDG autostart entry for the stable
AppImage path. If you move the file, turn launch at login off and on again
from the new location.

The embedded template uses `Icon=dev.jiradesk.JiraDesk`. The per-user copy
uses the absolute installed
content-addressed PNG path so GNOME Shell can show the icon immediately even
when its named-icon cache is stale. Missing permissions, an unavailable
home/data directory, or a missing bundled icon are non-fatal: registration is
skipped and the application still starts. Registration writes no credentials
or Jira data. On GNOME, this registration lets the shell resolve the
Wayland app ID to the desktop entry's human-facing `Name=Jira Desk` and
installed icon, so Alt-Tab and taskbar entries do not show the raw
`dev.jiradesk.JiraDesk` identifier.

To remove the integration, delete the desktop entry, the stable
`dev.jiradesk.JiraDesk.png`, and only the managed
`dev.jiradesk.JiraDesk-<fingerprint>.png` variants in that exact icon
directory (under the active `XDG_DATA_HOME`, or under `$HOME/.local/share`
when it is unset), then refresh the desktop shell if it caches application
metadata. Do not broadly delete unrelated icons. This does not remove the
AppImage or Jira Desk's local database.

The build excludes `libxkbcommon.so.0` from linuxdeploy's ELF rewriting and then copies the exact library linked by the release binary into the AppDir. This avoids a Fedora RELR relocation incompatibility in linuxdeploy's rewriting path. Because the library comes from the build host, AppImages should be built and tested on a compatible Linux distribution/ABI; the script resolves the host path from the binary rather than assuming a distro-specific library directory.
