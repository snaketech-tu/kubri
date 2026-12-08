//! The UI's files, served to devices, and the headers every answer to a device carries.

use std::borrow::Cow;
use std::path::{Component, Path, PathBuf};

use axum::http::{HeaderMap, HeaderValue, header};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ring::digest;

/// A file of the UI.
pub struct Asset {
    pub bytes: Cow<'static, [u8]>,
    pub mime: String,
}

/// Where the UI's files come from: the desktop app has them built in; tests and the server
/// read a folder.
pub trait Assets: Send + Sync {
    /// The file at `path`, such as `index.html` or `_app/immutable/entry/start.js`.
    fn get(&self, path: &str) -> Option<Asset>;
}

/// The UI's files in a folder, such as `ui/build`.
pub struct DirAssets(pub PathBuf);

impl Assets for DirAssets {
    fn get(&self, path: &str) -> Option<Asset> {
        let path = Path::new(path);
        // Only plain names below the folder: no `..`, no root, no drive.
        if !path.components().all(|c| matches!(c, Component::Normal(_))) {
            return None;
        }
        let bytes = std::fs::read(self.0.join(path)).ok()?;
        Some(Asset {
            bytes: Cow::Owned(bytes),
            mime: mime(path).to_owned(),
        })
    }
}

/// The type of a file of the UI, by its extension.
pub fn mime(path: &Path) -> &'static str {
    let extension = path.extension().and_then(|e| e.to_str()).unwrap_or_default();
    match extension.to_ascii_lowercase().as_str() {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "webmanifest" => "application/manifest+json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "txt" => "text/plain; charset=utf-8",
        "wasm" => "application/wasm",
        _ => "application/octet-stream",
    }
}

/// The content security policy for the UI whose page is `index`: scripts only from Kubri
/// itself and the page's own inline scripts, by their hash; connections only to Kubri; no
/// frames, plugins or forms elsewhere. Styles may be inline, as the editor sets them.
pub fn content_security_policy(index: &[u8]) -> String {
    let page = String::from_utf8_lossy(index);
    let hashes: String = inline_scripts(&page)
        .map(|script| {
            let hash = digest::digest(&digest::SHA256, script.as_bytes());
            format!(" 'sha256-{}'", STANDARD.encode(hash))
        })
        .collect();
    format!(
        "default-src 'self'; script-src 'self'{hashes}; style-src 'self' 'unsafe-inline'; \
         img-src 'self' data: blob:; font-src 'self' data:; connect-src 'self'; \
         manifest-src 'self'; worker-src 'self' blob:; object-src 'none'; base-uri 'none'; \
         form-action 'self'; frame-ancestors 'none'"
    )
}

/// The text of each `<script>` without a `src` in `page`.
fn inline_scripts(page: &str) -> impl Iterator<Item = &str> {
    page.split("<script").skip(1).filter_map(|rest| {
        let (attributes, rest) = rest.split_once('>')?;
        if attributes.contains("src=") {
            return None;
        }
        let (script, _) = rest.split_once("</script>")?;
        Some(script)
    })
}

/// Headers on every answer to a device.
pub fn secure(headers: &mut HeaderMap, csp: &HeaderValue) {
    let fixed = [
        (header::STRICT_TRANSPORT_SECURITY, "max-age=31536000"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::X_FRAME_OPTIONS, "DENY"),
        (header::REFERRER_POLICY, "no-referrer"),
        (
            header::HeaderName::from_static("cross-origin-opener-policy"),
            "same-origin",
        ),
        (
            header::HeaderName::from_static("cross-origin-resource-policy"),
            "same-origin",
        ),
        (
            header::HeaderName::from_static("permissions-policy"),
            "camera=(), microphone=(), geolocation=(), usb=(), payment=()",
        ),
    ];
    for (name, value) in fixed {
        headers.insert(name, HeaderValue::from_static(value));
    }
    headers.insert(header::CONTENT_SECURITY_POLICY, csp.clone());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serves_only_files_inside_the_folder() {
        let dir = std::env::temp_dir().join(format!("kubri-remote-assets-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("_app")).unwrap();
        std::fs::write(dir.join("index.html"), "<p>hi</p>").unwrap();
        std::fs::write(dir.join("_app/start.js"), "go()").unwrap();
        let assets = DirAssets(dir.join("_app"));
        let file = assets.get("start.js").unwrap();
        assert_eq!(
            (&*file.bytes, file.mime.as_str()),
            (&b"go()"[..], "text/javascript; charset=utf-8")
        );
        for outside in ["../index.html", "/etc/passwd", "./start.js", "", "missing.js"] {
            assert!(assets.get(outside).is_none(), "{outside}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn allows_the_page_s_own_inline_scripts_only() {
        let page = br#"<html><head><script src="/a.js"></script></head>
            <body><script>
                kit.start();
            </script><script type="module">x()</script></body></html>"#;
        let policy = content_security_policy(page);
        let hash = |s: &str| STANDARD.encode(digest::digest(&digest::SHA256, s.as_bytes()));
        let first = hash("\n                kit.start();\n            ");
        assert!(
            policy.contains(&format!(
                "script-src 'self' 'sha256-{first}' 'sha256-{}';",
                hash("x()")
            )),
            "{policy}"
        );
        assert!(!policy.contains("unsafe-eval") && !policy.contains("script-src 'self' 'unsafe-inline'"));
        assert!(policy.contains("frame-ancestors 'none'") && policy.contains("object-src 'none'"));
        assert!(content_security_policy(b"<p>no scripts</p>").contains("script-src 'self';"));
    }

    #[test]
    fn knows_the_types_of_the_ui_s_files() {
        assert_eq!(
            mime(Path::new("manifest.webmanifest")),
            "application/manifest+json"
        );
        assert_eq!(mime(Path::new("a/B.WOFF2")), "font/woff2");
        assert_eq!(mime(Path::new("demo.kubri")), "application/octet-stream");
    }
}
