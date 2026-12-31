use std::time::Duration;

use reqwest::{Client, StatusCode};
use serde::Deserialize;

use super::{Status, VERSION};

const LATEST: &str = "https://api.github.com/repos/vsrnth/jira-gpui/releases/latest";
const MAX_BYTES: usize = 1024 * 1024;

pub(super) async fn check() -> Status {
    // Native Shell's executor has no Tokio reactor. Keep networking and
    // response parsing off the UI thread, returning only display-safe state.
    let (send, receive) = tokio::sync::oneshot::channel();
    let worker = std::thread::Builder::new()
        .name("jira-desk-update".into())
        .spawn(move || {
            let result = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .ok()
                .and_then(|runtime| runtime.block_on(latest()).ok());
            let _ = send.send(result.unwrap_or(Status::Failed));
        });
    if worker.is_err() {
        return Status::Failed;
    }
    receive.await.unwrap_or(Status::Failed)
}

fn request() -> reqwest::Result<reqwest::RequestBuilder> {
    Ok(Client::builder()
        .https_only(true)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .timeout(Duration::from_secs(15))
        .user_agent("Jira-Desk")
        .build()?
        .get(LATEST)
        .header(reqwest::header::ACCEPT, "application/vnd.github+json"))
}

async fn latest() -> reqwest::Result<Status> {
    let mut response = request()?.send().await?;
    match response.status() {
        StatusCode::OK => {}
        StatusCode::NOT_FOUND => return Ok(Status::NoRelease),
        _ => return Ok(Status::Failed),
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if chunk.len() > MAX_BYTES - body.len() {
            return Ok(Status::Failed);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(compare(VERSION, &body).unwrap_or(Status::Failed))
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
}

fn compare(installed: &str, body: &[u8]) -> Option<Status> {
    let release: Release = serde_json::from_slice(body).ok()?;
    if release.draft || release.prerelease {
        return None;
    }
    let latest = release.tag_name.strip_prefix('v')?;
    Some(if version(latest)? > version(installed)? {
        Status::Available(latest.to_owned())
    } else {
        Status::Current
    })
}

// The packaging workflows use numeric triples with optional build suffixes
// (e.g. -local or a source SHA). Suffixes aren't chronologically ordered.
// A final release supersedes a suffixed build of the same numeric version.
fn version(value: &str) -> Option<([u32; 3], bool)> {
    if value.len() > 64 {
        return None;
    }
    let (core, stable) = match value.split_once('-') {
        Some((core, suffix)) => {
            if suffix.split(['.', '-']).any(|part| {
                part.is_empty() || !part.bytes().all(|byte| byte.is_ascii_alphanumeric())
            }) {
                return None;
            }
            (core, false)
        }
        None => (value, true),
    };
    let mut parts = core.split('.');
    let mut numbers = [0; 3];
    for number in &mut numbers {
        let part = parts.next()?;
        if !part.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        *number = part.parse().ok()?;
    }
    parts.next().is_none().then_some((numbers, stable))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_requests_public_release_metadata() {
        let request = request()
            .expect("client builds")
            .build()
            .expect("valid URL");
        assert_eq!(request.method(), reqwest::Method::GET);
        assert_eq!(
            request.url().as_str(),
            "https://api.github.com/repos/vsrnth/jira-gpui/releases/latest"
        );
        assert!(request.body().is_none());
        assert_eq!(request.headers().len(), 1);
        assert_eq!(
            request.headers()[reqwest::header::ACCEPT],
            "application/vnd.github+json"
        );
    }

    #[test]
    fn compares_packaged_versions_numerically_and_ignores_remote_links() {
        let release = br#"{"tag_name":"v0.1.10-local","draft":false,"prerelease":false,"html_url":"https://invalid.example/"}"#;
        assert_eq!(
            compare("0.1.9-local", release),
            Some(Status::Available("0.1.10-local".into()))
        );
        for installed in ["0.1.10-local", "0.1.10", "0.1.11", "0.2.0", "1.0.0"] {
            assert_eq!(compare(installed, release), Some(Status::Current));
        }
        let stable = br#"{"tag_name":"v0.1.10","draft":false,"prerelease":false}"#;
        assert_eq!(
            compare("0.1.10-local", stable),
            Some(Status::Available("0.1.10".into()))
        );
        assert_eq!(compare("unknown", stable), None);
    }

    #[test]
    fn rejects_unpublished_or_malformed_releases() {
        for body in [
            r#"{"tag_name":"v1.2.3","draft":true,"prerelease":false}"#,
            r#"{"tag_name":"v1.2.3","draft":false,"prerelease":true}"#,
            r#"{"tag_name":"v1.2.3"}"#,
            "invalid JSON",
        ] {
            assert_eq!(compare("0.1.0", body.as_bytes()), None);
        }
        for tag in [
            "1.2.3",
            "v1.2",
            "v1.2.3.4",
            "v1.2.3-",
            "v1.2.3-rc..1",
            "v1.2.3-https://example.org",
            "v1.2.3\n",
            "v+1.2.3",
            "v1.2.4294967296",
        ] {
            let release = serde_json::json!({"tag_name": tag, "draft": false, "prerelease": false});
            assert_eq!(
                compare("0.1.0", release.to_string().as_bytes()),
                None,
                "{tag:?}"
            );
        }
    }
}
