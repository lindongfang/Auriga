//! Native response policy for the S1 custom protocol. The WebView adapter supplies
//! the actual request origin, window identity and URI path.

use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

use crate::blob_io::open_readonly_blob;

const SAMPLE_BIN: &str = "s1-sample.bin";
const SAMPLE_HTML: &str = "s1-active.html";
const SAMPLE_SVG: &str = "s1-active.svg";
const MAX_RESPONSE_BYTES: u64 = 2 * 1024 * 1024;

pub struct BlobResponse {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
}

pub fn get(
    data: &Path,
    main_window: bool,
    main_origin: &str,
    origin: Option<&str>,
    uri_path: &str,
    range: Option<&str>,
) -> io::Result<BlobResponse> {
    let headers = vec![
        ("Cache-Control", "no-store".to_owned()),
        ("X-Content-Type-Options", "nosniff".to_owned()),
        ("Cross-Origin-Resource-Policy", "same-site".to_owned()),
    ];
    let mut response = BlobResponse {
        status: 403,
        headers,
        body: Vec::new(),
    };
    if !main_window || origin != Some(main_origin) {
        return Ok(response);
    }
    response.headers.extend([
        ("Access-Control-Allow-Origin", main_origin.to_owned()),
        (
            "Access-Control-Expose-Headers",
            "Content-Range, Cache-Control, X-Content-Type-Options, Cross-Origin-Resource-Policy"
                .to_owned(),
        ),
        ("Accept-Ranges", "bytes".to_owned()),
    ]);
    let (name, content_type) = match uri_path.strip_prefix('/') {
        Some(SAMPLE_BIN) => (SAMPLE_BIN, "application/octet-stream"),
        Some("s1-webview.bin") => ("s1-webview.bin", "application/octet-stream"),
        Some(SAMPLE_HTML) => (SAMPLE_HTML, "text/plain; charset=utf-8"),
        Some(SAMPLE_SVG) => (SAMPLE_SVG, "text/plain; charset=utf-8"),
        _ => {
            response.status = 404;
            return Ok(response);
        }
    };
    let mut file = open_readonly_blob(&data.join("blobs").join(name))?;
    let len = file.metadata()?.len();
    response
        .headers
        .push(("Content-Type", content_type.to_owned()));
    let (offset, count) = match range {
        Some(range) => {
            let Some((start, end)) = byte_range(range, len) else {
                response.status = 416;
                response
                    .headers
                    .push(("Content-Range", format!("bytes */{len}")));
                return Ok(response);
            };
            response.status = 206;
            response
                .headers
                .push(("Content-Range", format!("bytes {start}-{end}/{len}")));
            (start, end - start + 1)
        }
        None if len <= MAX_RESPONSE_BYTES => {
            response.status = 200;
            (0, len)
        }
        None => {
            response.status = 413;
            return Ok(response);
        }
    };
    let count = usize::try_from(count).map_err(io::Error::other)?;
    file.seek(SeekFrom::Start(offset))?;
    response.body.resize(count, 0);
    file.read_exact(&mut response.body)?;
    Ok(response)
}

fn byte_range(raw: &str, len: u64) -> Option<(u64, u64)> {
    let (start, end) = raw.strip_prefix("bytes=")?.split_once('-')?;
    let last = len.checked_sub(1)?;
    let (start, end) = if start.is_empty() {
        let suffix = end.parse::<u64>().ok()?.min(len);
        (len - suffix, last)
    } else {
        let start = start.parse::<u64>().ok()?;
        let end = if end.is_empty() {
            last
        } else {
            end.parse::<u64>().ok()?.min(last)
        };
        (start, end)
    };
    if start > end {
        return None;
    }
    Some((start, end.min(start.saturating_add(MAX_RESPONSE_BYTES - 1))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_wrong_or_missing_origin_before_accessing_any_file() -> io::Result<()> {
        let data = Path::new("no-fixture-required");
        let main = "http://tauri.localhost";
        for (is_main, origin) in [
            (true, None),
            (true, Some("http://external.invalid")),
            (false, Some(main)),
        ] {
            let response = get(data, is_main, main, origin, "/s1-sample.bin", None)?;
            assert_eq!(response.status, 403);
            assert!(response.body.is_empty());
            assert!(
                response
                    .headers
                    .iter()
                    .all(|(key, _)| *key != "Access-Control-Allow-Origin")
            );
        }
        Ok(())
    }

    #[test]
    fn verifies_windows_style_and_custom_scheme_origins_with_real_file_responses()
    -> Result<(), Box<dyn std::error::Error>> {
        let nonce = auriga_platform::random::generate_host_boot_id()?;
        let root = std::env::temp_dir().join(format!("auriga-blob-protocol-{nonce:016x}"));
        std::fs::create_dir(&root)?;
        let temp = TestDir(root);
        let blobs = temp.0.join("blobs");
        std::fs::create_dir(&blobs)?;
        std::fs::write(blobs.join(SAMPLE_BIN), b"0123456789")?;
        for name in [SAMPLE_HTML, SAMPLE_SVG] {
            std::fs::write(
                blobs.join(name),
                b"<script>document.title = 'unexpected'</script>",
            )?;
        }
        for origin in ["http://tauri.localhost", "tauri://localhost"] {
            let ranged = get(
                &temp.0,
                true,
                origin,
                Some(origin),
                "/s1-sample.bin",
                Some("bytes=2-5"),
            )?;
            assert_eq!(ranged.status, 206);
            assert_eq!(ranged.body, b"2345");
            for (key, value) in [
                ("Content-Range", "bytes 2-5/10"),
                ("Access-Control-Allow-Origin", origin),
                ("Cache-Control", "no-store"),
                ("X-Content-Type-Options", "nosniff"),
                ("Cross-Origin-Resource-Policy", "same-site"),
            ] {
                assert!(
                    ranged
                        .headers
                        .iter()
                        .any(|(actual_key, actual_value)| *actual_key == key
                            && actual_value == value)
                );
            }
            for name in [SAMPLE_HTML, SAMPLE_SVG] {
                let active = get(
                    &temp.0,
                    true,
                    origin,
                    Some(origin),
                    &format!("/{name}"),
                    None,
                )?;
                assert_eq!(active.status, 200);
                assert!(
                    active
                        .headers
                        .iter()
                        .any(|(key, value)| *key == "Content-Type"
                            && value == "text/plain; charset=utf-8")
                );
            }
        }
        let main = "tauri://localhost";
        for range in ["bytes=99-", "bytes=-0", "bytes=0-1,4-5"] {
            let invalid = get(
                &temp.0,
                true,
                main,
                Some(main),
                "/s1-sample.bin",
                Some(range),
            )?;
            assert_eq!(invalid.status, 416);
            assert!(
                invalid
                    .headers
                    .iter()
                    .any(|(key, value)| *key == "Content-Range" && value == "bytes */10")
            );
        }
        Ok(())
    }

    struct TestDir(std::path::PathBuf);

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}
