#[cfg(any(target_os = "linux", target_os = "macos", test))]
use std::collections::VecDeque;
#[cfg(target_os = "macos")]
use std::sync::atomic::{AtomicU32, Ordering};
#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::{
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex},
};

#[cfg(target_os = "linux")]
use std::task::Poll;

#[cfg(target_os = "linux")]
mod linux;

use jira_application::{
    ApplicationError, ErrorKind, NotificationPort, NotificationRequest, PortFuture,
};
#[cfg(any(target_os = "linux", target_os = "macos", test))]
use jira_domain::UpdateKind;
use jira_domain::{IssueId, UpdateEvent};

#[cfg(target_os = "linux")]
const APP_NAME: &str = "Jira Desk";
#[cfg(target_os = "linux")]
const APP_ICON: &str = "dev.jiradesk.JiraDesk";
#[cfg(target_os = "linux")]
const APP_DESKTOP_ENTRY: &str = "dev.jiradesk.JiraDesk";
const FAILURE_MESSAGE: &str = "desktop notification unavailable";
pub const TEST_NOTIFICATION_SUMMARY: &str = "Jira Desk notification test";
pub const TEST_NOTIFICATION_BODY: &str =
    "If this appears, Jira Desk desktop notifications are working.";

#[cfg(any(target_os = "linux", target_os = "macos", test))]
const MAX_RETAINED_HANDLES: usize = 32;

/// A local receipt for a notification accepted by the desktop service.
///
/// Linux receipts contain the daemon-assigned Freedesktop notification ID.
/// macOS receipts are process-local correlation tokens; the operating system's
/// string request ID is intentionally never exposed through this contract.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DesktopNotificationReceipt {
    notification_id: u32,
}

impl DesktopNotificationReceipt {
    pub const fn notification_id(self) -> u32 {
        self.notification_id
    }
}

/// A private handle abstraction lets deterministic tests exercise retention
/// without constructing a live desktop-service handle.
#[cfg(any(target_os = "linux", target_os = "macos"))]
trait RetainedNotificationHandle: Send + std::fmt::Debug {
    #[cfg(target_os = "linux")]
    fn poll_activation(&mut self) -> Poll<linux::Response> {
        Poll::Pending
    }

    #[cfg(target_os = "macos")]
    fn matches_press(&self, request_id: &str) -> bool;
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
impl RetainedNotificationHandle for notify_rust::NotificationHandle {
    #[cfg(target_os = "macos")]
    fn matches_press(&self, request_id: &str) -> bool {
        matches!(self.id(), notify_rust::NotificationId::Mac(id) if id == request_id)
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
struct RetainedNotification {
    handle: Box<dyn RetainedNotificationHandle>,
    issue_id: Option<IssueId>,
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
struct NotificationState {
    retained: BoundedRetention<RetainedNotification>,
    #[cfg(target_os = "macos")]
    activated: BoundedRetention<IssueId>,
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
impl Default for NotificationState {
    fn default() -> Self {
        Self {
            retained: BoundedRetention::new(MAX_RETAINED_HANDLES),
            #[cfg(target_os = "macos")]
            activated: BoundedRetention::new(MAX_RETAINED_HANDLES),
        }
    }
}

/// A strictly bounded FIFO retention queue. Retaining notification handles is
/// required by some desktop environments to keep the D-Bus connection alive;
/// evicting the oldest handle prevents an unbounded connection leak.
#[cfg(any(target_os = "linux", target_os = "macos", test))]
#[derive(Debug)]
struct BoundedRetention<T> {
    capacity: usize,
    items: VecDeque<T>,
}

#[cfg(any(target_os = "linux", target_os = "macos", test))]
impl<T> BoundedRetention<T> {
    fn new(capacity: usize) -> Self {
        Self {
            capacity,
            items: VecDeque::with_capacity(capacity),
        }
    }

    fn retain(&mut self, item: T) {
        if self.capacity == 0 {
            return;
        }
        if self.items.len() == self.capacity {
            let _ = self.items.pop_front();
        }
        self.items.push_back(item);
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.items.len()
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[derive(Debug)]
struct BackendNotification {
    #[cfg(target_os = "linux")]
    notification_id: u32,
    handle: Box<dyn RetainedNotificationHandle>,
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
struct BackendReceipt {
    #[cfg(target_os = "linux")]
    notification_id: u32,
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[derive(Debug)]
struct BackendError;

#[cfg(any(target_os = "linux", target_os = "macos"))]
type BackendFuture<'a> =
    Pin<Box<dyn Future<Output = Result<BackendNotification, BackendError>> + Send + 'a>>;

#[cfg(any(target_os = "linux", target_os = "macos"))]
trait NotificationBackend: Send + Sync + std::fmt::Debug {
    fn show<'a>(&'a self, notification: notify_rust::Notification) -> BackendFuture<'a>;
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[derive(Debug, Default)]
struct NotifyRustBackend;

#[cfg(any(target_os = "linux", target_os = "macos"))]
impl NotificationBackend for NotifyRustBackend {
    fn show<'a>(&'a self, notification: notify_rust::Notification) -> BackendFuture<'a> {
        Box::pin(async move {
            #[cfg(target_os = "linux")]
            if !notification.actions.is_empty() {
                return linux::show_actionable(notification)
                    .await
                    .map_err(|_| BackendError);
            }
            let handle = notification.show_async().await.map_err(|_| BackendError)?;
            Ok(BackendNotification {
                #[cfg(target_os = "linux")]
                notification_id: handle.id(),
                handle: Box::new(handle),
            })
        })
    }
}

#[cfg(target_os = "macos")]
#[derive(Debug)]
struct MacAuthorizationError;

#[cfg(target_os = "macos")]
type MacAuthorizationFuture<'a> =
    Pin<Box<dyn Future<Output = Result<bool, MacAuthorizationError>> + Send + 'a>>;

#[cfg(target_os = "macos")]
trait MacAuthorization: Send + Sync + std::fmt::Debug {
    fn request<'a>(&'a self) -> MacAuthorizationFuture<'a>;
    fn is_authorized<'a>(&'a self) -> MacAuthorizationFuture<'a>;
}

#[cfg(target_os = "macos")]
#[derive(Debug, Default)]
struct NotifyRustAuthorization;

/// mac-usernotifications installs a process-wide delegate when its worker
/// starts. Preserve NSH's launch-time delegate so NSH continues receiving
/// presses. Never start the worker (or touch the center) in an unbundled app.
/// The delegate is thread-local to this operation and cannot cross an await.
#[cfg(target_os = "macos")]
async fn initialize_mac_notifications()
-> Result<Option<mac_usernotifications::NotificationSettings>, MacAuthorizationError> {
    use objc2_user_notifications::UNUserNotificationCenter;
    static INITIALIZED: std::sync::Once = std::sync::Once::new();
    if INITIALIZED.is_completed() {
        return Ok(None);
    }
    mac_usernotifications::check_bundle().map_err(|_| MacAuthorizationError)?;
    blocking::unblock(|| {
        let mut initial = None;
        INITIALIZED.call_once(|| {
            let center = UNUserNotificationCenter::currentNotificationCenter();
            let delegate = center.delegate();
            initial = Some(mac_usernotifications::blocking::get_notification_settings());
            if let Some(delegate) = delegate {
                center.setDelegate(Some(&delegate));
            }
        });
        initial.transpose().map_err(|_| MacAuthorizationError)
    })
    .await
}

#[cfg(target_os = "macos")]
impl MacAuthorization for NotifyRustAuthorization {
    fn request<'a>(&'a self) -> MacAuthorizationFuture<'a> {
        Box::pin(async {
            initialize_mac_notifications().await?;
            notify_rust::request_auth()
                .await
                .map_err(|_| MacAuthorizationError)
        })
    }

    fn is_authorized<'a>(&'a self) -> MacAuthorizationFuture<'a> {
        Box::pin(async {
            let settings = match initialize_mac_notifications().await? {
                Some(settings) => settings,
                None => notify_rust::get_notification_settings()
                    .await
                    .map_err(|_| MacAuthorizationError)?,
            };
            Ok(matches!(
                settings.authorization_status,
                mac_usernotifications::AuthorizationStatus::Authorized
                    | mac_usernotifications::AuthorizationStatus::Provisional
                    | mac_usernotifications::AuthorizationStatus::Ephemeral
            ))
        })
    }
}

#[cfg_attr(not(any(target_os = "linux", target_os = "macos")), derive(Default))]
#[derive(Clone)]
pub struct FreedesktopNotificationPort {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    state: Arc<Mutex<NotificationState>>,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    backend: Arc<dyn NotificationBackend>,
    #[cfg(target_os = "macos")]
    authorization: Arc<dyn MacAuthorization>,
}

impl std::fmt::Debug for FreedesktopNotificationPort {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FreedesktopNotificationPort")
            .finish_non_exhaustive()
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
impl Default for FreedesktopNotificationPort {
    fn default() -> Self {
        Self {
            state: Arc::default(),
            backend: Arc::new(NotifyRustBackend),
            #[cfg(target_os = "macos")]
            authorization: Arc::new(NotifyRustAuthorization),
        }
    }
}

impl NotificationPort for FreedesktopNotificationPort {
    fn deliver<'a>(&'a self, request: NotificationRequest) -> PortFuture<'a, ()> {
        Box::pin(async move { self.deliver_notification(request.event).await })
    }
}

impl FreedesktopNotificationPort {
    pub fn new() -> Self {
        Self::default()
    }

    /// Poll from the active session. Use the optional, single-use Wayland
    /// activation token as the window startup ID immediately before presenting.
    #[cfg(target_os = "linux")]
    pub fn take_linux_activation(&self) -> Option<(IssueId, Option<String>)> {
        let mut state = self.state.lock().unwrap_or_else(|err| err.into_inner());
        let mut activation = None;
        state.retained.items.retain_mut(|entry| {
            let Some(issue_id) = &entry.issue_id else {
                return true; // Diagnostics never participate in activation.
            };
            if activation.is_some() {
                return true;
            }
            match entry.handle.poll_activation() {
                Poll::Pending => true,
                Poll::Ready(linux::Response::Closed) => false,
                Poll::Ready(linux::Response::Activated(token)) => {
                    activation = Some((issue_id.clone(), token));
                    false
                }
            }
        });
        activation
    }

    /// Poll from the shell while this session is active. Clones share the same
    /// single-consumer queue. A newly constructed port never sees prior clicks.
    /// On macOS also forward native presses through `record_notification_press`.
    #[cfg(not(target_os = "linux"))]
    pub fn take_activated_issue(&self) -> Option<IssueId> {
        #[cfg(target_os = "macos")]
        {
            let mut state = self.state.lock().unwrap_or_else(|err| err.into_inner());
            state.activated.items.pop_front()
        }
        #[cfg(not(target_os = "macos"))]
        None
    }

    /// Forward each opaque request ID from NSH's foreign notification handler
    /// to the current session. No user data is parsed from the OS response.
    #[cfg(target_os = "macos")]
    pub fn record_notification_press(&self, request_id: &str) {
        let mut state = self.state.lock().unwrap_or_else(|err| err.into_inner());
        let retained = &mut state.retained.items;
        if let Some(index) = retained
            .iter()
            .position(|entry| entry.issue_id.is_some() && entry.handle.matches_press(request_id))
            && let Some(issue_id) = retained.remove(index).and_then(|entry| entry.issue_id)
        {
            state.activated.retain(issue_id);
        }
    }

    /// Send a fixed local diagnostic notification without contacting Jira or
    /// mutating the local cache. The receipt is returned only after the
    /// desktop service accepts the request.
    pub fn test_notification<'a>(&'a self) -> PortFuture<'a, DesktopNotificationReceipt> {
        Box::pin(async move { self.send_test_notification().await })
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn retain_handle(
        &self,
        handle: Box<dyn RetainedNotificationHandle>,
        issue_id: Option<IssueId>,
    ) {
        let mut state = self.state.lock().unwrap_or_else(|err| err.into_inner());
        state
            .retained
            .retain(RetainedNotification { handle, issue_id });
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    async fn show_and_retain(
        &self,
        notification: notify_rust::Notification,
        issue_id: Option<IssueId>,
    ) -> Result<BackendReceipt, ApplicationError> {
        let result = self
            .backend
            .show(notification)
            .await
            .map_err(|_| notification_error())?;
        #[cfg(target_os = "linux")]
        let receipt = BackendReceipt {
            notification_id: result.notification_id,
        };
        #[cfg(target_os = "macos")]
        let receipt = BackendReceipt {};
        self.retain_handle(result.handle, issue_id);
        Ok(receipt)
    }

    #[cfg(all(test, target_os = "linux"))]
    fn with_backend(backend: Arc<dyn NotificationBackend>) -> Self {
        Self {
            state: Arc::default(),
            backend,
        }
    }

    #[cfg(all(test, target_os = "macos"))]
    fn with_backend(
        backend: Arc<dyn NotificationBackend>,
        authorization: Arc<dyn MacAuthorization>,
    ) -> Self {
        Self {
            state: Arc::default(),
            backend,
            authorization,
        }
    }

    #[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
    fn retained_handle_count(&self) -> usize {
        self.state
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .retained
            .len()
    }
}

#[cfg(any(target_os = "linux", test))]
fn notification_content(event: &UpdateEvent) -> (String, String) {
    let body = match &event.kind {
        UpdateKind::FieldChanged { field, .. } => format!("Field changed: {field}"),
        UpdateKind::AssigneeChanged { .. } => "Issue assigned to you".to_owned(),
        UpdateKind::CommentAdded { .. } => "You were mentioned in a comment".to_owned(),
        _ => event_kind_label(&event.kind).to_owned(),
    };
    (event.issue_key.to_string(), body)
}

#[cfg(any(target_os = "linux", target_os = "macos", test))]
fn event_kind_label(kind: &UpdateKind) -> &'static str {
    match kind {
        UpdateKind::IssueAddedToView => "Issue added",
        UpdateKind::IssueRemovedFromView => "Issue removed",
        UpdateKind::IssueUpdated => "Issue updated",
        UpdateKind::StatusChanged { .. } => "Status changed",
        UpdateKind::AssigneeChanged { .. } => "Assignee changed",
        UpdateKind::PriorityChanged { .. } => "Priority changed",
        UpdateKind::DueDateChanged { .. } => "Due date changed",
        UpdateKind::SummaryChanged { .. } => "Summary changed",
        UpdateKind::ParentChanged { .. } => "Parent changed",
        UpdateKind::CommentAdded { .. } => "Comment added",
        UpdateKind::FieldChanged { .. } => "Field changed",
    }
}

fn notification_error() -> ApplicationError {
    ApplicationError::new(ErrorKind::Notification, FAILURE_MESSAGE)
}

#[cfg(target_os = "linux")]
fn event_notification(event: &UpdateEvent) -> notify_rust::Notification {
    let (summary, body) = notification_content(event);
    let mut notification = notify_rust::Notification::new();
    notification
        .appname(APP_NAME)
        .summary(&summary)
        .body(&body)
        .action("default", "")
        .icon(APP_ICON)
        .hint(notify_rust::Hint::DesktopEntry(
            APP_DESKTOP_ENTRY.to_owned(),
        ))
        .timeout(notify_rust::Timeout::Never);
    notification
}

#[cfg(target_os = "macos")]
fn event_notification(event: &UpdateEvent) -> notify_rust::Notification {
    let summary = event.issue_key.to_string();
    let body = event_kind_label(&event.kind);
    notify_rust::Notification::new()
        .summary(&summary)
        .body(body)
        .timeout(notify_rust::Timeout::Never)
        .finalize()
}

#[cfg(target_os = "linux")]
fn test_notification() -> notify_rust::Notification {
    let mut notification = notify_rust::Notification::new();
    notification
        .appname(APP_NAME)
        .summary(TEST_NOTIFICATION_SUMMARY)
        .body(TEST_NOTIFICATION_BODY)
        .icon(APP_ICON)
        .hint(notify_rust::Hint::DesktopEntry(
            APP_DESKTOP_ENTRY.to_owned(),
        ))
        .timeout(notify_rust::Timeout::Never);
    notification
}

#[cfg(target_os = "macos")]
fn test_notification() -> notify_rust::Notification {
    notify_rust::Notification::new()
        .summary(TEST_NOTIFICATION_SUMMARY)
        .body(TEST_NOTIFICATION_BODY)
        .timeout(notify_rust::Timeout::Never)
        .finalize()
}

#[cfg(target_os = "macos")]
static NEXT_MAC_RECEIPT: AtomicU32 = AtomicU32::new(1);

#[cfg(target_os = "macos")]
fn allocate_nonzero_receipt(counter: &AtomicU32) -> u32 {
    loop {
        let current = counter.load(Ordering::Relaxed);
        let next = if current == u32::MAX {
            1
        } else if current == 0 {
            2
        } else {
            current + 1
        };
        if counter
            .compare_exchange(current, next, Ordering::Relaxed, Ordering::Relaxed)
            .is_ok()
        {
            return if current == 0 { 1 } else { current };
        }
    }
}

impl FreedesktopNotificationPort {
    async fn deliver_notification(&self, event: UpdateEvent) -> Result<(), ApplicationError> {
        #[cfg(target_os = "linux")]
        {
            self.show_and_retain(event_notification(&event), Some(event.issue_id))
                .await?;
            Ok(())
        }

        #[cfg(target_os = "macos")]
        {
            if !self
                .authorization
                .is_authorized()
                .await
                .map_err(|_| notification_error())?
            {
                return Err(notification_error());
            }
            self.show_and_retain(event_notification(&event), Some(event.issue_id))
                .await?;
            Ok(())
        }

        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        {
            let _ = (self, event);
            Err(notification_error())
        }
    }

    async fn send_test_notification(&self) -> Result<DesktopNotificationReceipt, ApplicationError> {
        #[cfg(target_os = "linux")]
        {
            let backend_receipt = self.show_and_retain(test_notification(), None).await?;
            let receipt = DesktopNotificationReceipt {
                notification_id: backend_receipt.notification_id,
            };
            Ok(receipt)
        }

        #[cfg(target_os = "macos")]
        {
            if !self
                .authorization
                .request()
                .await
                .map_err(|_| notification_error())?
            {
                return Err(notification_error());
            }
            self.show_and_retain(test_notification(), None).await?;
            let receipt = DesktopNotificationReceipt {
                notification_id: allocate_nonzero_receipt(&NEXT_MAC_RECEIPT),
            };
            Ok(receipt)
        }

        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        {
            let _ = self;
            Err(notification_error())
        }
    }
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;
