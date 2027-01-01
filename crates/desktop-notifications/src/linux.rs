//! Use notify-rust's Freedesktop payload and the same zbus transport, but
//! subscribe *before* Notify on the sending connection. Some daemons unicast
//! actions, and attaching a listener after delivery can miss an immediate click.

use std::{
    collections::HashMap,
    pin::Pin,
    task::{Context, Poll, Waker},
    time::{Duration, Instant},
};

use futures_lite::Stream;
use zbus::{Message, Proxy, message::Sequence, proxy::SignalStream, zvariant::Value};

use super::{BackendNotification, RetainedNotificationHandle};

const SERVICE: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";

pub(super) async fn show_actionable(
    notification: notify_rust::Notification,
) -> zbus::Result<BackendNotification> {
    let connection = zbus::Connection::session().await?;
    let proxy = Proxy::new(&connection, SERVICE, PATH, SERVICE).await?;
    // An unavailable action listener must not suppress or retry delivery.
    let signals = proxy.receive_all_signals().await.ok();
    let hints: HashMap<&str, Value<'_>> = notification.hints.iter().map(Into::into).collect();
    let reply = proxy
        .call_method(
            "Notify",
            &(
                &notification.appname,
                0_u32,
                &notification.icon,
                &notification.summary,
                &notification.body,
                &notification.actions,
                hints,
                i32::from(notification.timeout),
            ),
        )
        .await?;
    let notification_id = reply.body().deserialize()?;
    Ok(BackendNotification {
        notification_id,
        handle: Box::new(ActionListener {
            _connection: connection,
            signals,
            notification_id,
            sender: reply.header().sender().map(ToString::to_string),
            accepted: reply.recv_position(),
            token: None,
        }),
    })
}

#[derive(Debug, Eq, PartialEq)]
pub(super) enum Response {
    Activated(Option<String>),
    Closed,
}

const MAX_TOKEN_BYTES: usize = 1024;
const TOKEN_LIFETIME: Duration = Duration::from_secs(30);

struct ActionListener {
    _connection: zbus::Connection,
    signals: Option<SignalStream<'static>>,
    notification_id: u32,
    sender: Option<String>,
    accepted: Sequence,
    token: Option<(String, Instant)>,
}

impl std::fmt::Debug for ActionListener {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ActionListener").finish_non_exhaustive()
    }
}

impl RetainedNotificationHandle for ActionListener {
    fn poll_activation(&mut self) -> Poll<Response> {
        let (Some(signals), Some(sender)) = (&mut self.signals, &self.sender) else {
            return Poll::Pending;
        };
        // The shell polls periodically. Bound work even during a signal flood.
        let mut cx = Context::from_waker(Waker::noop());
        for _ in 0..64 {
            let message = match Pin::new(&mut *signals).poll_next(&mut cx) {
                Poll::Ready(Some(message)) => message,
                Poll::Ready(None) => return Poll::Ready(Response::Closed),
                Poll::Pending => break,
            };
            if message.recv_position() > self.accepted
                && let Some(activated) = response(
                    &message,
                    sender,
                    self.notification_id,
                    &mut self.token,
                    Instant::now(),
                )
            {
                return Poll::Ready(activated);
            }
        }
        Poll::Pending
    }
}

fn response(
    message: &Message,
    sender: &str,
    notification_id: u32,
    token: &mut Option<(String, Instant)>,
    now: Instant,
) -> Option<Response> {
    let header = message.header();
    // The service name can change owners and a new daemon can reuse old IDs.
    if header.sender()?.as_str() != sender {
        return None;
    }
    match header.member()?.as_str() {
        "ActivationToken" | "ActionInvoked" => {
            let body = message.body();
            let (id, value) = body.deserialize::<(u32, &str)>().ok()?;
            if id != notification_id {
                return None;
            }
            if header.member()?.as_str() == "ActivationToken" {
                // Borrow the untrusted string until its size has been checked.
                *token = (value.len() <= MAX_TOKEN_BYTES
                    && !value.trim().is_empty()
                    && !value.chars().any(char::is_control))
                .then(|| (value.to_owned(), now));
                return None;
            }
            let token = token
                .take()
                .filter(|(_, received)| now.saturating_duration_since(*received) <= TOKEN_LIFETIME)
                .map(|(value, _)| value);
            (value == "default").then_some(Response::Activated(token))
        }
        "NotificationClosed" => {
            let (id, _) = message.body().deserialize::<(u32, u32)>().ok()?;
            (id == notification_id).then_some(Response::Closed)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signal(member: &str) -> zbus::message::Builder<'_> {
        Message::signal(PATH, SERVICE, member)
            .expect("valid signal")
            .sender(":1.17")
            .expect("valid sender")
    }

    fn action(key: &str) -> Message {
        signal("ActionInvoked")
            .build(&(41_u32, key))
            .expect("valid action")
    }

    fn activation_token(value: &str) -> Message {
        signal("ActivationToken")
            .build(&(41_u32, value))
            .expect("valid token signal")
    }

    #[test]
    fn only_a_matching_daemons_default_action_activates() {
        let check = |message: &Message, sender: &str, id| {
            response(message, sender, id, &mut None, Instant::now())
        };
        let click = action("default");
        assert_eq!(check(&click, ":1.17", 41), Some(Response::Activated(None)));
        assert_eq!(check(&click, ":1.18", 41), None);
        assert_eq!(check(&click, ":1.17", 42), None);
        assert_eq!(check(&action("other"), ":1.17", 41), None);
        let close = signal("NotificationClosed")
            .build(&(41_u32, 2_u32))
            .expect("valid close");
        assert_eq!(check(&close, ":1.17", 41), Some(Response::Closed));
        assert_eq!(check(&close, ":1.17", 42), None);
        let malformed = signal("ActionInvoked").build(&41_u32).expect("message");
        assert_eq!(check(&malformed, ":1.17", 41), None);
    }

    #[test]
    fn activation_token_is_scoped_to_the_sender_and_notification_and_consumed_once() {
        let now = Instant::now();
        let mut token = None;
        let mut check =
            |message: &Message, sender: &str, id| response(message, sender, id, &mut token, now);
        assert_eq!(check(&activation_token("current"), ":1.17", 41), None);
        assert_eq!(check(&activation_token("other-daemon"), ":1.19", 41), None);
        assert_eq!(check(&activation_token("other-id"), ":1.17", 42), None);
        let click = action("default");
        assert_eq!(check(&click, ":1.17", 42), None);
        assert_eq!(
            check(&click, ":1.17", 41),
            Some(Response::Activated(Some("current".into())))
        );
        assert_eq!(check(&click, ":1.17", 41), Some(Response::Activated(None)));
    }

    #[test]
    fn invalid_and_expired_tokens_do_not_prevent_opening_an_issue() {
        let now = Instant::now();
        let mut token = None;
        let mut check = |message: &Message, at| response(message, ":1.17", 41, &mut token, at);
        let click = action("default");
        for invalid in ["", "  ", "abc\n", &"x".repeat(MAX_TOKEN_BYTES + 1)] {
            assert_eq!(check(&activation_token("previous"), now), None);
            assert_eq!(check(&activation_token(invalid), now), None);
            assert_eq!(check(&click, now), Some(Response::Activated(None)));
        }
        assert_eq!(check(&activation_token("stale"), now), None);
        let later = now + TOKEN_LIFETIME + Duration::from_secs(1);
        assert_eq!(check(&click, later), Some(Response::Activated(None)));
    }
}
