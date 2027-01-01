#![allow(dead_code, unused_imports)]

//! Best-effort per-user integration for directly launched AppImages.
//!
//! Registration is gated on the AppImage runtime environment. The mounted
//! AppDir remains the source of truth for the desktop entry and icon, while
//! host-side writes are bounded and atomic.

use std::{
    env, fs,
    fs::{File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

#[cfg(unix)]
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

const APPLICATIONS_DIRECTORY: &str = "applications";
const ICON_DIRECTORY: &str = "icons/hicolor/256x256/apps";
const DESKTOP_FILENAME: &str = "dev.jiradesk.JiraDesk.desktop";
const ICON_FILENAME: &str = "dev.jiradesk.JiraDesk.png";
const ICON_CACHE_PREFIX: &str = "dev.jiradesk.JiraDesk-";
const ICON_CACHE_SUFFIX: &str = ".png";
const DESKTOP_SOURCE: &str = "usr/share/applications/dev.jiradesk.JiraDesk.desktop";
const ICON_SOURCE: &str = "usr/share/icons/hicolor/256x256/apps/dev.jiradesk.JiraDesk.png";
const MAX_DESKTOP_BYTES: usize = 64 * 1024;
const MAX_ICON_BYTES: usize = 1024 * 1024;
const ENV_APPIMAGE: &str = "APPIMAGE";
const ENV_APPDIR: &str = "APPDIR";
const ENV_XDG_DATA_HOME: &str = "XDG_DATA_HOME";
const ENV_HOME: &str = "HOME";

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct RegistrationError;

pub(crate) fn register_from_environment() -> Result<bool, RegistrationError> {
    let appimage = env::var_os(ENV_APPIMAGE).map(PathBuf::from);
    let appdir = env::var_os(ENV_APPDIR).map(PathBuf::from);
    let xdg_data_home = env::var_os(ENV_XDG_DATA_HOME).map(PathBuf::from);
    let home = env::var_os(ENV_HOME).map(PathBuf::from);
    let Ok(Some((data_home, appdir, appimage))) = resolve_environment(
        appimage.as_deref(),
        appdir.as_deref(),
        xdg_data_home.as_deref(),
        home.as_deref(),
    ) else {
        return Ok(false);
    };

    let changed = register(&data_home, &appdir, &appimage)?;
    let applications = data_home.join(APPLICATIONS_DIRECTORY);
    if changed && applications.join("mimeinfo.cache").is_file() {
        // Refresh only the existing user cache. The OS and user choose the default.
        let _ = std::process::Command::new("update-desktop-database")
            .arg(applications)
            .status();
    }
    Ok(true)
}

fn resolve_environment(
    appimage: Option<&Path>,
    appdir: Option<&Path>,
    xdg_data_home: Option<&Path>,
    home: Option<&Path>,
) -> Result<Option<(PathBuf, PathBuf, PathBuf)>, RegistrationError> {
    let (Some(appimage), Some(appdir)) = (appimage, appdir) else {
        return Ok(None);
    };
    if !appimage.is_absolute() || !appdir.is_absolute() {
        return Ok(None);
    }
    let Some(data_home) = resolve_data_home(xdg_data_home, home) else {
        return Ok(None);
    };
    let appimage = fs::canonicalize(appimage).map_err(|_| RegistrationError)?;
    let appdir = fs::canonicalize(appdir).map_err(|_| RegistrationError)?;
    if !appimage.is_file() || !appdir.is_dir() {
        return Ok(None);
    }
    if appimage.to_str().is_none()
        || appimage
            .to_str()
            .is_some_and(|path| path.chars().any(char::is_control))
    {
        return Ok(None);
    }
    Ok(Some((data_home, appdir, appimage)))
}

fn resolve_data_home(xdg_data_home: Option<&Path>, home: Option<&Path>) -> Option<PathBuf> {
    if let Some(path) = xdg_data_home
        .filter(|path| !path.as_os_str().is_empty())
        .filter(|path| path.is_absolute())
    {
        return Some(path.to_path_buf());
    }
    let home = home.filter(|path| !path.as_os_str().is_empty())?;
    home.is_absolute()
        .then(|| home.join(".local").join("share"))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum LoginEntry {
    Disabled,
    Current,
    OtherCopy,
}

/// An AppImage's current_exe() lives on a transient mount. Only use the
/// runtime's stable, absolute launcher, and never write on a status read.
pub(crate) fn appimage_login(change: Option<bool>) -> Result<LoginEntry, RegistrationError> {
    let config = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            env::var_os(ENV_HOME)
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
                .map(|home| home.join(".config"))
        })
        .ok_or(RegistrationError)?;
    let launcher = env::var_os(ENV_APPIMAGE)
        .map(PathBuf::from)
        .ok_or(RegistrationError)?;
    login_entry(&config.join("autostart"), &launcher, change)
}

fn login_entry(
    dir: &Path,
    launcher: &Path,
    change: Option<bool>,
) -> Result<LoginEntry, RegistrationError> {
    if !launcher.is_absolute() || !launcher.is_file() {
        return Err(RegistrationError);
    }
    let launcher = launcher.canonicalize().map_err(|_| RegistrationError)?;
    let path = launcher
        .to_str()
        .filter(|p| !p.chars().any(char::is_control))
        .ok_or(RegistrationError)?;
    let exec = format!(r#"Exec="{}""#, escape_exec_argument(path));
    let entry = format!(
        "[Desktop Entry]\nType=Application\nName=Jira Desk\n{exec}\nTryExec={}\nX-JiraDesk-AppImage=true\n",
        escape_key_file_value(path),
    );
    let file = dir.join(DESKTOP_FILENAME);
    let current = match fs::symlink_metadata(&file) {
        Ok(meta) if meta.is_file() => read_bounded(&file, MAX_DESKTOP_BYTES)?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        _ => return Err(RegistrationError),
    };
    let text = std::str::from_utf8(&current).map_err(|_| RegistrationError)?;
    if !text.is_empty() && !text.lines().any(|line| line == "X-JiraDesk-AppImage=true") {
        return Err(RegistrationError);
    }
    match change {
        None if text.is_empty()
            || text.lines().any(|line| {
                matches!(
                    line.trim(),
                    "Hidden=true" | "X-GNOME-Autostart-enabled=false"
                )
            }) =>
        {
            Ok(LoginEntry::Disabled)
        }
        None if text.lines().any(|line| line == exec) => Ok(LoginEntry::Current),
        None => Ok(LoginEntry::OtherCopy),
        Some(true) => {
            ensure_directory(dir)?;
            atomic_write(&file, entry.as_bytes())?;
            Ok(LoginEntry::Current)
        }
        Some(false) => {
            if !text.is_empty() {
                fs::remove_file(file).map_err(|_| RegistrationError)?;
            }
            Ok(LoginEntry::Disabled)
        }
    }
}

fn register(data_home: &Path, appdir: &Path, appimage: &Path) -> Result<bool, RegistrationError> {
    let desktop_source = source_inside_appdir(appdir, DESKTOP_SOURCE)?;
    let icon_source = source_inside_appdir(appdir, ICON_SOURCE)?;
    let desktop_template = read_bounded(&desktop_source, MAX_DESKTOP_BYTES)?;
    let icon = read_bounded(&icon_source, MAX_ICON_BYTES)?;
    validate_png(&icon)?;
    let icon_directory = data_home.join(ICON_DIRECTORY);
    let stable_icon_target = icon_directory.join(ICON_FILENAME);
    let cache_icon_target = icon_directory.join(content_addressed_icon_filename(&icon));
    let desktop = rewrite_desktop_entry(&desktop_template, appimage, &cache_icon_target)?;

    let applications = data_home.join(APPLICATIONS_DIRECTORY);
    ensure_directory(&applications)?;
    ensure_directory(&icon_directory)?;

    // Install the icon first so a newly installed desktop entry never points
    // at a missing icon. Keep the stable named copy for notification clients;
    // the content-addressed copy avoids stale decoded Shell icon textures.
    // rename replaces a target symlink itself.
    atomic_write(&cache_icon_target, &icon)?;
    atomic_write(&stable_icon_target, &icon)?;
    let target = applications.join(DESKTOP_FILENAME);
    if fs::symlink_metadata(&target).is_ok_and(|meta| meta.is_file())
        && read_bounded(&target, MAX_DESKTOP_BYTES).as_ref() == Ok(&desktop)
    {
        return Ok(false);
    }
    atomic_write(&target, &desktop)?;
    Ok(true)
}

fn source_inside_appdir(appdir: &Path, relative: &str) -> Result<PathBuf, RegistrationError> {
    let source = fs::canonicalize(appdir.join(relative)).map_err(|_| RegistrationError)?;
    if !source.starts_with(appdir) || !source.is_file() {
        return Err(RegistrationError);
    }
    Ok(source)
}

fn read_bounded(path: &Path, max_bytes: usize) -> Result<Vec<u8>, RegistrationError> {
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(|_| RegistrationError)?
        .take((max_bytes + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| RegistrationError)?;
    if bytes.len() > max_bytes {
        return Err(RegistrationError);
    }
    Ok(bytes)
}

fn rewrite_desktop_entry(
    template: &[u8],
    appimage: &Path,
    icon_path: &Path,
) -> Result<Vec<u8>, RegistrationError> {
    if template.len() > MAX_DESKTOP_BYTES {
        return Err(RegistrationError);
    }
    let template = std::str::from_utf8(template).map_err(|_| RegistrationError)?;
    let appimage = appimage.to_str().ok_or(RegistrationError)?;
    if appimage.is_empty() || appimage.chars().any(char::is_control) {
        return Err(RegistrationError);
    }
    if !icon_path.is_absolute() {
        return Err(RegistrationError);
    }
    let icon_path = icon_path.to_str().ok_or(RegistrationError)?;
    if icon_path.chars().any(char::is_control) {
        return Err(RegistrationError);
    }
    let escaped = escape_exec_argument(appimage);
    let escaped_icon = escape_key_file_value(icon_path);
    let replacement = format!(r#"Exec="{escaped}" %u"#);

    let mut output = String::with_capacity(template.len() + replacement.len());
    let mut replacements = 0;
    let mut names = 0;
    let mut icons = 0;
    let mut exec_lines = 0;
    let mut name_lines = 0;
    let mut icon_lines = 0;
    let mut icon_replacements = 0;
    for line in template.split_inclusive('\n') {
        let (body, ending) = line
            .strip_suffix('\n')
            .map_or((line, ""), |line| (line, "\n"));
        if body == "Exec=jira-gpui %u" {
            output.push_str(&replacement);
            output.push_str(ending);
            replacements += 1;
        } else if body == "Icon=dev.jiradesk.JiraDesk" {
            output.push_str("Icon=");
            output.push_str(&escaped_icon);
            output.push_str(ending);
            icon_replacements += 1;
        } else {
            output.push_str(line);
        }
        exec_lines += usize::from(body.starts_with("Exec="));
        name_lines += usize::from(body.starts_with("Name="));
        icon_lines += usize::from(body.starts_with("Icon="));
        names += usize::from(body == "Name=Jira Desk");
        icons += usize::from(body == "Icon=dev.jiradesk.JiraDesk");
    }
    if replacements != 1
        || exec_lines != 1
        || name_lines != 1
        || icon_lines != 1
        || icon_replacements != 1
        || names != 1
        || icons != 1
        || output.len() > MAX_DESKTOP_BYTES
    {
        return Err(RegistrationError);
    }
    Ok(output.into_bytes())
}

fn escape_key_file_value(value: &str) -> String {
    let backslash = 92_u8 as char;
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        if character == backslash {
            escaped.push(backslash);
        }
        escaped.push(character);
    }
    escaped
}

// FNV-1a is deliberately small and deterministic here. This fingerprint is
// only a cache-busting filename, not an integrity or security hash.
fn content_addressed_icon_filename(icon: &[u8]) -> String {
    format!(
        "{ICON_CACHE_PREFIX}{:016x}{ICON_CACHE_SUFFIX}",
        icon_fingerprint(icon)
    )
}

fn icon_fingerprint(icon: &[u8]) -> u64 {
    let mut fingerprint = 0xcbf29ce484222325_u64;
    for byte in icon {
        fingerprint ^= u64::from(*byte);
        fingerprint = fingerprint.wrapping_mul(0x100000001b3_u64);
    }
    fingerprint
}

fn escape_exec_argument(path: &str) -> String {
    let backslash = 92_u8 as char;
    let mut escaped = String::with_capacity(path.len());
    for character in path.chars() {
        match character {
            '"' => {
                escaped.push(backslash);
                escaped.push('"');
            }
            '$' => {
                escaped.push(backslash);
                escaped.push('$');
            }
            '%' => escaped.push_str("%%"),
            character if character == backslash => {
                escaped.push(backslash);
                escaped.push(backslash);
            }
            character if character == 96_u8 as char => {
                escaped.push(backslash);
                escaped.push(character);
            }
            _ => escaped.push(character),
        }
    }
    // Key-file string unescaping happens before Exec argument parsing.
    escape_key_file_value(&escaped)
}

fn validate_png(icon: &[u8]) -> Result<(), RegistrationError> {
    if icon.len() > MAX_ICON_BYTES || icon.len() < 24 {
        return Err(RegistrationError);
    }
    if &icon[..8] != b"\x89PNG\r\n\x1a\n" || &icon[12..16] != b"IHDR" {
        return Err(RegistrationError);
    }
    let width = u32::from_be_bytes(icon[16..20].try_into().map_err(|_| RegistrationError)?);
    let height = u32::from_be_bytes(icon[20..24].try_into().map_err(|_| RegistrationError)?);
    (width == 256 && height == 256)
        .then_some(())
        .ok_or(RegistrationError)
}

fn ensure_directory(path: &Path) -> Result<(), RegistrationError> {
    let created = match fs::symlink_metadata(path) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() || !metadata.is_dir() {
                return Err(RegistrationError);
            }
            false
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            fs::create_dir_all(path).map_err(|_| RegistrationError)?;
            true
        }
        Err(_) => return Err(RegistrationError),
    };
    let metadata = fs::symlink_metadata(path).map_err(|_| RegistrationError)?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(RegistrationError);
    }
    if created {
        #[cfg(unix)]
        fs::set_permissions(path, fs::Permissions::from_mode(0o755))
            .map_err(|_| RegistrationError)?;
    }
    Ok(())
}

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), RegistrationError> {
    let max_bytes = if path.extension().and_then(|extension| extension.to_str()) == Some("png") {
        MAX_ICON_BYTES
    } else {
        MAX_DESKTOP_BYTES
    };
    if bytes.len() > max_bytes {
        return Err(RegistrationError);
    }
    let parent = path.parent().ok_or(RegistrationError)?;
    let filename = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or(RegistrationError)?;
    let pid = std::process::id();
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| RegistrationError)?
        .as_nanos();

    for attempt in 0..8u8 {
        let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let temporary = parent.join(format!(
            ".{filename}.{pid}-{timestamp}-{counter}-{attempt}.tmp"
        ));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        options.mode(0o644);
        let mut file = match options.open(&temporary) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return Err(RegistrationError),
        };
        let result = (|| {
            file.write_all(bytes).map_err(|_| RegistrationError)?;
            file.sync_all().map_err(|_| RegistrationError)?;
            drop(file);
            fs::rename(&temporary, path).map_err(|_| RegistrationError)?;
            File::open(parent)
                .and_then(|directory| directory.sync_all())
                .map_err(|_| RegistrationError)
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        return result;
    }
    Err(RegistrationError)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::PathBuf, time::SystemTime};

    const DESKTOP: &[u8] =
        include_bytes!("../../../packaging/appimage/dev.jiradesk.JiraDesk.desktop");

    fn temporary_root(label: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        std::env::temp_dir().join(format!(
            "jira-desk-desktop-{label}-{}-{nonce}",
            std::process::id()
        ))
    }

    fn png_256() -> Vec<u8> {
        png_256_with(0)
    }

    fn png_256_with(marker: u8) -> Vec<u8> {
        let mut png = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR".to_vec();
        png.extend_from_slice(&256_u32.to_be_bytes());
        png.extend_from_slice(&256_u32.to_be_bytes());
        png.extend_from_slice(&[8, 6, 0, 0, 0]);
        png.push(marker);
        png
    }

    fn fixture(root: &Path) -> (PathBuf, PathBuf, PathBuf) {
        let appdir = root.join("appdir");
        fs::create_dir_all(appdir.join("usr/share/applications")).expect("desktop dir");
        fs::create_dir_all(appdir.join("usr/share/icons/hicolor/256x256/apps")).expect("icon dir");
        let appimage = root.join("Jira Desk.AppImage");
        fs::write(&appimage, b"appimage").expect("appimage");
        fs::write(appdir.join(DESKTOP_SOURCE), DESKTOP).expect("desktop");
        fs::write(appdir.join(ICON_SOURCE), png_256()).expect("icon");
        (
            appdir.canonicalize().expect("canonical appdir"),
            appimage,
            root.join("data"),
        )
    }

    fn assert_cache_icon_filename(path: &Path) {
        let filename = path
            .file_name()
            .and_then(|name| name.to_str())
            .expect("filename");
        assert!(filename.starts_with(ICON_CACHE_PREFIX));
        assert!(filename.ends_with(ICON_CACHE_SUFFIX));
        let fingerprint =
            &filename[ICON_CACHE_PREFIX.len()..filename.len() - ICON_CACHE_SUFFIX.len()];
        assert_eq!(fingerprint.len(), 16);
        assert!(
            fingerprint
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        );
    }

    #[test]
    fn login_only_writes_for_explicit_changes_and_uses_the_stable_launcher() {
        let root = temporary_root("login");
        let (_, launcher, _) = fixture(&root);
        let dir = root.join("autostart");
        let file = dir.join(DESKTOP_FILENAME);
        assert_eq!(login_entry(&dir, &launcher, None), Ok(LoginEntry::Disabled));
        assert!(!dir.exists());
        assert_eq!(
            login_entry(&dir, &launcher, Some(true)),
            Ok(LoginEntry::Current)
        );
        let desktop = fs::read_to_string(&file).expect("read login entry");
        let stable = launcher.canonicalize().expect("canonical launcher");
        assert!(desktop.contains(&format!(r#"Exec="{}""#, stable.display())));
        assert!(!desktop.contains("%u"));
        assert_eq!(login_entry(&dir, &launcher, None), Ok(LoginEntry::Current));
        assert_eq!(
            login_entry(&dir, &launcher, Some(false)),
            Ok(LoginEntry::Disabled)
        );
        assert!(!file.exists());
        login_entry(&dir, &launcher, Some(true)).expect("enable again");
        let moved = root.join("Jira Desk v2.AppImage");
        fs::rename(&launcher, &moved).expect("move");
        assert_eq!(login_entry(&dir, &moved, None), Ok(LoginEntry::OtherCopy));
        assert_eq!(fs::read_to_string(&file).expect("untouched"), desktop);
        login_entry(&dir, &moved, Some(false)).expect("remove old login item");
        assert!(!file.exists());
        let launcher = moved;
        fs::write(&file, "Exec=another-app").expect("foreign entry");
        assert!(login_entry(&dir, &launcher, Some(true)).is_err());
        assert!(login_entry(&dir, &launcher, Some(false)).is_err());
        assert_eq!(
            fs::read_to_string(file).expect("read foreign"),
            "Exec=another-app"
        );
        fs::remove_dir_all(root).expect("clean up");
    }

    #[test]
    fn skips_without_a_real_appimage_environment_or_with_relative_values() {
        let root = temporary_root("skip");
        assert_eq!(
            resolve_environment(
                None,
                None,
                Some(Path::new("/xdg")),
                Some(Path::new("/home"))
            )
            .expect("resolve"),
            None
        );
        assert_eq!(
            resolve_environment(
                Some(Path::new("appimage")),
                Some(Path::new("/appdir")),
                Some(Path::new("/xdg")),
                Some(Path::new("/home"))
            )
            .expect("resolve"),
            None
        );
        assert!(!root.exists());
    }

    #[test]
    fn resolves_data_home_and_home_fallback_only_when_absolute() {
        assert_eq!(
            resolve_data_home(Some(Path::new("/xdg")), Some(Path::new("/home"))),
            Some(PathBuf::from("/xdg"))
        );
        assert_eq!(
            resolve_data_home(None, Some(Path::new("/home"))),
            Some(PathBuf::from("/home/.local/share"))
        );
        assert_eq!(
            resolve_data_home(Some(Path::new("relative")), Some(Path::new("/home"))),
            Some(PathBuf::from("/home/.local/share"))
        );
        assert_eq!(resolve_data_home(None, Some(Path::new("relative"))), None);
    }

    #[test]
    fn rewrites_exact_exec_line_and_escapes_special_characters() {
        let appimage = format!(
            "/tmp/Jira Desk \"release\\100%$file{}tick.AppImage",
            96_u8 as char
        );
        let icon_path = Path::new(r#"/tmp/icons/Jira Desk\icon.png"#);
        let result =
            rewrite_desktop_entry(DESKTOP, Path::new(&appimage), icon_path).expect("desktop");
        assert!(
            std::str::from_utf8(&result)
                .expect("utf8")
                .contains("Name=Jira Desk")
        );
        assert!(
            std::str::from_utf8(&result)
                .expect("utf8")
                .contains(r#"Icon=/tmp/icons/Jira Desk\\icon.png"#)
        );
        assert!(
            std::str::from_utf8(&result)
                .expect("utf8")
                .contains(&format!(
                    r#"Exec="/tmp/Jira Desk \\"release\\\\100%%\\$file\\{}tick.AppImage" %u"#,
                    96_u8 as char
                ))
        );
        assert!(rewrite_desktop_entry(DESKTOP, Path::new("/tmp/new\nline"), icon_path).is_err());
        assert!(
            rewrite_desktop_entry(
                DESKTOP,
                Path::new("/tmp/jira.AppImage"),
                Path::new("icon.png")
            )
            .is_err()
        );
        assert!(
            rewrite_desktop_entry(
                DESKTOP,
                Path::new("/tmp/jira.AppImage"),
                Path::new("/tmp/icon\n.png")
            )
            .is_err()
        );
    }

    #[test]
    fn rejects_ambiguous_unlocalized_desktop_fields() {
        let template = [
            DESKTOP,
            b"Name=Attacker\n",
            b"Icon=attacker\n",
            b"Exec=attacker\n",
        ]
        .concat();
        assert!(
            rewrite_desktop_entry(
                &template,
                Path::new("/tmp/jira.AppImage"),
                Path::new("/tmp/icon.png")
            )
            .is_err()
        );
    }

    #[test]
    fn invalid_source_or_template_writes_nothing() {
        let root = temporary_root("invalid");
        let (appdir, appimage, data) = fixture(&root);
        fs::write(appdir.join(DESKTOP_SOURCE), b"Name=invalid\n").expect("invalid desktop");
        assert!(register(&data, &appdir, &appimage).is_err());
        assert!(!data.exists());
        fs::write(appdir.join(DESKTOP_SOURCE), DESKTOP).expect("desktop");
        fs::write(appdir.join(ICON_SOURCE), b"not png").expect("invalid icon");
        assert!(register(&data, &appdir, &appimage).is_err());
        assert!(!data.exists());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn installs_exact_targets_and_updates_repeatedly() {
        let root = temporary_root("install");
        let (appdir, appimage, data) = fixture(&root);
        assert!(register(&data, &appdir, &appimage).expect("first install"));
        let desktop_path = data.join(APPLICATIONS_DIRECTORY).join(DESKTOP_FILENAME);
        let stable_icon_path = data.join(ICON_DIRECTORY).join(ICON_FILENAME);
        assert_eq!(fs::read(&stable_icon_path).expect("stable icon"), png_256());
        let first_desktop = fs::read_to_string(&desktop_path).expect("desktop");
        assert!(first_desktop.contains("Name=Jira Desk"));
        let cache_icon_path = PathBuf::from(
            first_desktop
                .lines()
                .find_map(|line| line.strip_prefix("Icon="))
                .expect("cache icon path"),
        );
        assert_ne!(cache_icon_path, stable_icon_path);
        assert_eq!(fs::read(&cache_icon_path).expect("cache icon"), png_256());
        assert_cache_icon_filename(&cache_icon_path);
        assert!(first_desktop.contains(&format!(r#"Exec="{}" %u"#, appimage.display())));
        assert!(first_desktop.contains("MimeType=x-scheme-handler/jiradesk;"));
        assert!(!register(&data, &appdir, &appimage).expect("repeat update"));
        assert_eq!(
            fs::read_to_string(&desktop_path).expect("desktop"),
            first_desktop
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn content_addressed_icon_path_changes_for_new_content_and_stays_for_repeat() {
        let root = temporary_root("content-addressed");
        let (appdir, appimage, data) = fixture(&root);
        let icon_source = appdir.join(ICON_SOURCE);
        let icon_a = png_256_with(1);
        let icon_b = png_256_with(2);
        fs::write(&icon_source, &icon_a).expect("icon a");

        register(&data, &appdir, &appimage).expect("register a");
        let desktop_path = data.join(APPLICATIONS_DIRECTORY).join(DESKTOP_FILENAME);
        let desktop_a = fs::read_to_string(&desktop_path).expect("desktop a");
        let icon_path_a = PathBuf::from(
            desktop_a
                .lines()
                .find_map(|line| line.strip_prefix("Icon="))
                .expect("icon a path"),
        );
        assert_cache_icon_filename(&icon_path_a);
        assert!(icon_path_a.exists());
        assert_eq!(fs::read(&icon_path_a).expect("icon a bytes"), icon_a);

        fs::write(&icon_source, &icon_b).expect("icon b");
        register(&data, &appdir, &appimage).expect("register b");
        let desktop_b = fs::read_to_string(&desktop_path).expect("desktop b");
        let icon_path_b = PathBuf::from(
            desktop_b
                .lines()
                .find_map(|line| line.strip_prefix("Icon="))
                .expect("icon b path"),
        );
        assert_cache_icon_filename(&icon_path_b);
        assert_ne!(icon_path_a, icon_path_b);
        assert!(icon_path_b.exists());
        assert_eq!(fs::read(&icon_path_b).expect("icon b bytes"), icon_b);

        register(&data, &appdir, &appimage).expect("repeat b");
        let desktop_b_repeat = fs::read_to_string(&desktop_path).expect("desktop b repeat");
        assert_eq!(desktop_b_repeat, desktop_b);
        assert_eq!(
            fs::read(data.join(ICON_DIRECTORY).join(ICON_FILENAME)).expect("stable icon"),
            icon_b
        );
        let _ = fs::remove_dir_all(root);
    }

    #[cfg(unix)]
    #[test]
    fn replaces_target_symlink_without_following_it() {
        let root = temporary_root("symlink");
        let (appdir, appimage, data) = fixture(&root);
        assert!(register(&data, &appdir, &appimage).expect("first install"));
        let desktop_path = data.join(APPLICATIONS_DIRECTORY).join(DESKTOP_FILENAME);
        let old = root.join("old-desktop");
        fs::write(&old, b"must not be changed").expect("old");
        fs::remove_file(&desktop_path).expect("remove");
        std::os::unix::fs::symlink(&old, &desktop_path).expect("symlink");
        register(&data, &appdir, &appimage).expect("replace symlink");
        assert!(
            !fs::symlink_metadata(&desktop_path)
                .expect("target")
                .file_type()
                .is_symlink()
        );
        assert_eq!(fs::read(&old).expect("old target"), b"must not be changed");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn embedded_fixture_png_is_bounded_and_256_pixels() {
        let png = png_256();
        validate_png(&png).expect("png");
        assert!(png.len() < MAX_ICON_BYTES);
    }
}
