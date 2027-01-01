//! Authenticated attachment reads, bounded image decoding and explicit local saves.

use std::{
    fs::OpenOptions,
    io::{Cursor, Write},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use jira_application::{AttachmentDownloadRequest, CancellationToken};
use jira_domain::{AttachmentMetadata, IssueId};
use nsh_core::{file_dialog::SaveDialog, prelude::*};

use crate::live_workspace::LiveWorkspace;

#[allow(dead_code)]
pub(super) mod policy;

pub(super) const MAX_ATTACHMENT_DOWNLOAD_BYTES: usize = 64 * 1024 * 1024;
const MAX_IMAGE_BYTES: usize = 8 * 1024 * 1024;
static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(1);

pub(super) const fn inline_image_width() -> usize {
    policy::MAX_IMAGE_REQUEST_WIDTH
}
pub(super) const fn inline_image_height() -> usize {
    policy::MAX_IMAGE_REQUEST_HEIGHT
}
pub(super) const fn inline_image_max_bytes() -> usize {
    policy::MAX_IMAGE_REQUEST_BYTES
}

pub(super) fn image_diagnostic(
    cached_mime: &str,
    response_mime: &str,
    bytes: &[u8],
    resident: usize,
) -> (
    crate::diagnostics::ResponseMime,
    crate::diagnostics::ImageSignature,
    crate::diagnostics::ImagePreflight,
    bool,
) {
    use crate::diagnostics::{ImagePreflight, ImageSignature, ResponseMime};
    let mime = match policy::MediaMime::classify(response_mime) {
        policy::MediaMime::Png => ResponseMime::Png,
        policy::MediaMime::Jpeg => ResponseMime::Jpeg,
        policy::MediaMime::Gif => ResponseMime::Gif,
        policy::MediaMime::Webp => ResponseMime::Webp,
        policy::MediaMime::OctetStream => ResponseMime::OctetStream,
        policy::MediaMime::Unsupported => ResponseMime::Unsupported,
    };
    let signature = match policy::image_signature(bytes) {
        policy::MediaSignature::Png => ImageSignature::Png,
        policy::MediaSignature::Jpeg => ImageSignature::Jpeg,
        policy::MediaSignature::Gif => ImageSignature::Gif,
        policy::MediaSignature::Webp => ImageSignature::Webp,
        policy::MediaSignature::Unknown => ImageSignature::Unknown,
    };
    let preflight =
        match policy::image_response_preflight(cached_mime, response_mime, bytes, resident) {
            policy::MediaPreflight::Accepted => ImagePreflight::Accepted,
            policy::MediaPreflight::Empty => ImagePreflight::Empty,
            policy::MediaPreflight::UnsupportedCachedMime => ImagePreflight::UnsupportedCachedMime,
            policy::MediaPreflight::ResponseMimeRejected => ImagePreflight::ResponseMimeRejected,
            policy::MediaPreflight::SignatureRejected => ImagePreflight::SignatureRejected,
            policy::MediaPreflight::AggregateRejected => ImagePreflight::AggregateRejected,
        };
    (
        mime,
        signature,
        preflight,
        preflight == ImagePreflight::Accepted,
    )
}

pub(super) fn safe_image_pixels(
    cached_mime_type: &str,
    response_mime_type: &str,
    bytes: &[u8],
) -> Option<(u32, u32, Vec<u8>)> {
    if bytes.is_empty() || bytes.len() > MAX_IMAGE_BYTES {
        return None;
    }
    let format = policy::fetched_image_format(cached_mime_type, response_mime_type, bytes)?;
    let format = match format {
        policy::MediaFormat::Png => image::ImageFormat::Png,
        policy::MediaFormat::Jpeg => image::ImageFormat::Jpeg,
        policy::MediaFormat::Gif => image::ImageFormat::Gif,
        policy::MediaFormat::Webp => image::ImageFormat::WebP,
    };
    let dimensions = image::ImageReader::with_format(Cursor::new(bytes), format)
        .into_dimensions()
        .ok()?;
    let dimension_pixels = u64::from(dimensions.0).checked_mul(u64::from(dimensions.1))?;
    if dimensions.0 == 0
        || dimensions.1 == 0
        || dimensions.0 > 1_600
        || dimensions.1 > 1_200
        || dimension_pixels > 1_600 * 1_200
    {
        return None;
    }
    let mut reader = image::ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(1_600);
    limits.max_image_height = Some(1_200);
    limits.max_alloc = Some(16 * 1024 * 1024);
    reader.limits(limits);
    let decoded = reader.decode().ok()?;
    let width = decoded.width();
    let height = decoded.height();
    let pixels = u64::from(width).checked_mul(u64::from(height))?;
    if width == 0 || height == 0 || pixels > 1_600 * 1_200 {
        return None;
    }
    let rgba = decoded.to_rgba8().into_raw();
    (rgba.len() == usize::try_from(pixels.checked_mul(4)?).ok()?).then_some((width, height, rgba))
}

pub(super) fn download_button(
    owner: Owner,
    workspace: Signal<Option<Arc<LiveWorkspace>>>,
    issue_id: IssueId,
    attachment: AttachmentMetadata,
    message: Signal<String>,
    busy: Signal<bool>,
) -> impl IntoElement {
    let filename = sanitized_filename(&attachment.filename);
    let too_large = attachment.size_bytes > MAX_ATTACHMENT_DOWNLOAD_BYTES as u64;
    super::issue_action(format!("Download attachment {filename}"))
        .test_id("issue-attachment-download")
        .on_press(move || {
            if busy.get() {
                return;
            }
            if too_large {
                message.set("This file exceeds 64 MiB. Download it from Jira in your browser.".to_owned());
                return;
            }
            let Some(workspace) = workspace.get() else {
                message.set("Connect to Jira before downloading attachments.".to_owned());
                return;
            };
            let picker = pick_save_path(
                SaveDialog::new()
                    .file_name(filename.clone())
                    .title("Save Jira attachment")
                    .button_label("Save"),
            );
            busy.set(true);
            message.set(format!("Choose where to save {filename}."));
            let request = AttachmentDownloadRequest {
                site_id: workspace.site_id().clone(),
                issue_id: issue_id.clone(),
                attachment_id: attachment.id.clone(),
                max_bytes: MAX_ATTACHMENT_DOWNLOAD_BYTES,
            };
            let filename = filename.clone();
            owner.run(|| {
                spawn(async move {
                    let destination = match picker.await {
                        Ok(Some(path)) => path,
                        Ok(None) => {
                            busy.set(false);
                            message.set(String::new());
                            return;
                        }
                        Err(_) => {
                            busy.set(false);
                            message.set("Couldn’t open the save dialog. Try Download again or save the file from Jira in your browser.".to_owned());
                            return;
                        }
                    };
                    let cancellation = CancellationToken::new();
                    message.set(format!("Downloading {filename}…"));
                    // A single request follows one explicit user action. Errors are reported without retry.
                    let content = match workspace.download_attachment(request, &cancellation).await
                    {
                        Ok(content) if content.bytes.len() <= MAX_ATTACHMENT_DOWNLOAD_BYTES => {
                            content
                        }
                        Ok(_) => {
                            busy.set(false);
                            message.set(
                                "This file exceeds 64 MiB. Download it from Jira in your browser."
                                    .to_owned(),
                            );
                            return;
                        }
                        Err(_) => {
                            busy.set(false);
                            message.set("Couldn’t download the file. Check your connection and Jira access, then try Download again.".to_owned());
                            return;
                        }
                    };
                    let temporary = temp_path(&destination);
                    let write_path = temporary.clone();
                    let bytes = content.bytes;
                    let final_path = destination.clone();
                    let write = blocking(move || {
                        let result = write_new_file(&write_path, &bytes)
                            .and_then(|()| std::fs::rename(&write_path, &final_path));
                        if result.is_err() {
                            let _ = std::fs::remove_file(&write_path);
                        }
                        result
                    })
                    .await;
                    busy.set(false);
                    if !matches!(write, Ok(Ok(()))) {
                        message.set("Couldn’t save the file. Choose a writable folder with enough space and try Download again.".to_owned());
                        return;
                    }
                    message.set(saved_attachment_message(&destination));
                })
            });
        })
        .child(text(if too_large {
            "Too large to download"
        } else {
            "Download"
        }))
}

fn saved_attachment_message(destination: &std::path::Path) -> String {
    match destination.file_name().and_then(|name| name.to_str()) {
        Some(name) if !name.chars().any(char::is_control) => format!("Saved {name}."),
        _ => "Attachment saved.".to_owned(),
    }
}

fn sanitized_filename(value: &str) -> String {
    let leaf = std::path::Path::new(value)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("jira-attachment");
    let mut output = String::with_capacity(leaf.len().min(160));
    for character in leaf.chars().take(160) {
        if !character.is_control() && !matches!(character, '/' | '\\' | ':') {
            output.push(character);
        }
    }
    let output = output.trim().trim_matches('.');
    if output.is_empty() {
        "jira-attachment".to_owned()
    } else {
        output.to_owned()
    }
}

fn temp_path(destination: &std::path::Path) -> PathBuf {
    let token = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let name = destination
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("jira-attachment");
    destination.with_file_name(format!(
        ".{name}.jira-desk-{}-{token}.part",
        std::process::id()
    ))
}

fn write_new_file(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_attachment_uses_only_the_chosen_filename() {
        use std::path::Path;
        assert_eq!(
            saved_attachment_message(Path::new("/private/reports/Résumé (2).pdf")),
            "Saved Résumé (2).pdf."
        );
        assert_eq!(
            saved_attachment_message(Path::new("/private/unsafe\nname")),
            "Attachment saved."
        );
    }

    #[test]
    fn filename_sanitization_keeps_only_a_bounded_leaf_name() {
        assert_eq!(sanitized_filename("../../report.pdf"), "report.pdf");
        assert_eq!(sanitized_filename("\0/../"), "jira-attachment");
        assert!(sanitized_filename(&"a".repeat(300)).len() <= 160);
    }

    #[test]
    fn image_decode_rejects_non_image_bytes_and_oversized_payloads() {
        assert!(safe_image_pixels("image/png", "image/png", b"not an image").is_none());
        assert!(
            safe_image_pixels("image/png", "image/png", &vec![0; MAX_IMAGE_BYTES + 1]).is_none()
        );
        assert!(safe_image_pixels("text/plain", "text/plain", b"not an image").is_none());
    }

    #[test]
    fn bounded_decoder_accepts_every_policy_supported_image_format() {
        use image::ImageEncoder;

        let rgba = [0x22, 0x88, 0xcc, 0xff].repeat(4);
        let rgb = [0x22, 0x88, 0xcc].repeat(4);
        let cases = [
            ("image/png", {
                let mut bytes = Vec::new();
                image::codecs::png::PngEncoder::new(&mut bytes)
                    .write_image(&rgba, 2, 2, image::ExtendedColorType::Rgba8)
                    .expect("encode PNG fixture");
                bytes
            }),
            ("image/jpeg", {
                let mut bytes = Vec::new();
                image::codecs::jpeg::JpegEncoder::new(&mut bytes)
                    .encode(&rgb, 2, 2, image::ExtendedColorType::Rgb8)
                    .expect("encode JPEG fixture");
                bytes
            }),
            ("image/gif", {
                let mut bytes = Vec::new();
                image::codecs::gif::GifEncoder::new(&mut bytes)
                    .encode(&rgba, 2, 2, image::ExtendedColorType::Rgba8)
                    .expect("encode GIF fixture");
                bytes
            }),
            ("image/webp", {
                let mut bytes = Vec::new();
                image::codecs::webp::WebPEncoder::new_lossless(&mut bytes)
                    .encode(&rgba, 2, 2, image::ExtendedColorType::Rgba8)
                    .expect("encode WebP fixture");
                bytes
            }),
        ];

        for (mime, bytes) in cases {
            let (width, height, pixels) = safe_image_pixels(mime, mime, &bytes)
                .unwrap_or_else(|| panic!("bounded decode rejected {mime}"));
            assert_eq!((width, height), (2, 2), "{mime}");
            assert_eq!(pixels.len(), 2 * 2 * 4, "{mime}");
        }
    }

    #[test]
    fn bounded_decode_accepts_octet_stream_and_jpeg_aliases_with_valid_signatures() {
        let rgb = [0x44, 0x99, 0xdd].repeat(4);
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut jpeg)
            .encode(&rgb, 2, 2, image::ExtendedColorType::Rgb8)
            .expect("encode JPEG fixture");

        assert!(safe_image_pixels("image/jpeg", "application/octet-stream", &jpeg).is_some());
        assert!(safe_image_pixels("image/jpg", "image/jpeg", &jpeg).is_some());
        assert!(safe_image_pixels("text/plain", "application/octet-stream", &jpeg).is_none());
        assert!(safe_image_pixels("image/jpeg", "text/plain", &jpeg).is_none());
    }

    #[test]
    fn valid_signature_with_corrupt_payload_passes_preflight_but_fails_bounded_decode() {
        let corrupt_png = b"\x89PNG\r\n\x1a\ncorrupt payload";
        let (_, _, preflight, accepted) =
            image_diagnostic("image/png", "application/octet-stream", corrupt_png, 0);
        assert!(accepted, "fixture must reach native decode after preflight");
        assert_eq!(preflight, crate::diagnostics::ImagePreflight::Accepted);
        assert!(safe_image_pixels("image/png", "application/octet-stream", corrupt_png).is_none());
    }
}
