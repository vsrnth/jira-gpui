//! Read the actual login item. Only an explicit checkbox change writes it.
use super::*;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Status {
    Reading,
    Ready(bool),
    Failed(bool),
    ApprovalRequired,
    #[cfg(target_os = "linux")]
    OtherCopy,
    #[cfg(target_os = "linux")]
    Unavailable,
}

impl Status {
    pub(super) fn enabled(self) -> bool {
        match self {
            #[cfg(target_os = "linux")]
            Self::OtherCopy => true,
            _ => matches!(self, Self::Ready(true) | Self::Failed(true)),
        }
    }

    pub(super) fn disabled(self) -> bool {
        match self {
            #[cfg(target_os = "linux")]
            Self::Unavailable => true,
            _ => self == Self::Reading,
        }
    }
}

pub(super) fn request(desktop: Desktop, change: Option<bool>) {
    desktop.owner.run(move || {
        desktop.login.set(Status::Reading);
        spawn(async move { desktop.login.set(apply(change).await) });
    });
}

async fn apply(change: Option<bool>) -> Status {
    #[cfg(target_os = "linux")]
    if appimage_environment() {
        use crate::desktop_integration::LoginEntry;
        return match super::background_task(move || {
            crate::desktop_integration::appimage_login(change)
        })
        .await
        {
            Some(Ok(LoginEntry::Current)) => Status::Ready(true),
            Some(Ok(LoginEntry::Disabled)) => Status::Ready(false),
            Some(Ok(LoginEntry::OtherCopy)) => Status::OtherCopy,
            _ => Status::Unavailable,
        };
    }
    if let Some(enabled) = change {
        let result = set_launch_at_login(enabled).await;
        let actual = launch_at_login().await;
        if result.is_err() {
            return Status::Failed(actual);
        }
        if enabled && !actual {
            return Status::ApprovalRequired;
        }
        return Status::Ready(actual);
    }
    Status::Ready(launch_at_login().await)
}

#[cfg(target_os = "linux")]
pub(super) fn appimage_environment() -> bool {
    // Never fall back to the temporary mounted executable, even when the
    // runtime supplied an incomplete or invalid environment.
    std::env::var_os("APPIMAGE").is_some() || std::env::var_os("APPDIR").is_some()
}
