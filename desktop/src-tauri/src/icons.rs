//! Icons for the editor: an installed app's own icon, or a website's tab icon. Both come back
//! as `data:` URLs; the editor shrinks them to the 128×128 PNG a Key stores.

use std::{process::Command, sync::Arc, time::Duration};

use tokio_rustls::rustls::crypto::ring;

const MAX_PAGE: u64 = 1024 * 1024;
const MAX_ICON: u64 = 512 * 1024;

/// macOS: asks the system for the icon of the app `open -a` would launch.
pub fn app_icon(app: &str) -> Result<String, String> {
    if !cfg!(target_os = "macos") {
        return Err("App icons only work on macOS so far.".into());
    }
    // The app name goes in as an argument, never into the script text.
    const SCRIPT: &str = r#"
        ObjC.import("AppKit");
        function run(argv) {
            const ws = $.NSWorkspace.sharedWorkspace;
            const path = ws.fullPathForApplication(argv[0]);
            if (!path.js) return "";
            const icon = ws.iconForFile(path);
            const rep = $.NSBitmapImageRep.imageRepWithData(icon.TIFFRepresentation);
            const png = rep.representationUsingTypeProperties($.NSBitmapImageFileTypePNG, $());
            return png.base64EncodedStringWithOptions(0).js;
        }"#;
    let out = Command::new("osascript")
        .args(["-l", "JavaScript", "-e", SCRIPT, "--", app])
        .output()
        .map_err(|e| format!("Couldn't run osascript: {e}"))?;
    let base64 = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if base64.is_empty() {
        return Err(format!("Couldn't find an app called \"{app}\"."));
    }
    Ok(format!("data:image/png;base64,{base64}"))
}

/// Fetches a site's own icon: the Apple touch icon (big, so sharp on a Key), else the
/// `<link rel=icon>`, else `/favicon.ico`. Only the site itself is asked.
pub fn site_icon(url: &str) -> Result<String, String> {
    let origin = origin_of(url).ok_or("Icons need a web address starting with http:// or https://.")?;
    let agent = client();
    let page = fetch(&agent, url, MAX_PAGE).map(|(_, body)| String::from_utf8_lossy(&body).into_owned());
    let candidates = page
        .map(|html| icon_links(&html))
        .unwrap_or_default()
        .into_iter()
        .map(|href| resolve(&origin, url, &href))
        .chain(std::iter::once(format!("{origin}/favicon.ico")));
    for candidate in candidates {
        if let Ok((kind, bytes)) = fetch(&agent, &candidate, MAX_ICON) {
            if kind.starts_with("image/") && !bytes.is_empty() {
                return Ok(format!("data:{kind};base64,{}", base64(&bytes)));
            }
        }
    }
    Err("That site doesn't seem to have an icon.".into())
}

fn client() -> ureq::Agent {
    // The same crypto as the Wi-Fi listener, so there's one TLS stack to build (no C toolchain).
    #[allow(deprecated)]
    let tls = ureq::tls::TlsConfig::builder()
        .unversioned_rustls_crypto_provider(Arc::new(ring::default_provider()))
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(Duration::from_secs(6)))
        .max_redirects(5)
        .build()
        .new_agent()
}

fn fetch(agent: &ureq::Agent, url: &str, limit: u64) -> Result<(String, Vec<u8>), String> {
    let mut response = agent.get(url).call().map_err(|e| e.to_string())?;
    let kind = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .map(|v| v.split(';').next().unwrap_or("").trim().to_lowercase())
        .unwrap_or_default();
    let body = response.body_mut().with_config().limit(limit).read_to_vec().map_err(|e| e.to_string())?;
    Ok((kind, body))
}

/// `https://example.com` from `https://example.com/a/b?c`.
fn origin_of(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let host = rest.split(['/', '?', '#']).next().filter(|h| !h.is_empty())?;
    Some(format!("{scheme}://{host}"))
}

fn resolve(origin: &str, page: &str, href: &str) -> String {
    if href.starts_with("http://") || href.starts_with("https://") {
        href.to_string()
    } else if let Some(rest) = href.strip_prefix("//") {
        format!("{}://{rest}", origin.split("://").next().unwrap_or("https"))
    } else if href.starts_with('/') {
        format!("{origin}{href}")
    } else {
        // Relative to the page's folder.
        let path = page.split(['?', '#']).next().unwrap_or(page);
        let base = if path.len() > origin.len() { &path[..path.rfind('/').unwrap_or(path.len())] } else { origin };
        format!("{base}/{href}")
    }
}

/// Icon `href`s from `<link>` tags, Apple touch icons first. A forgiving scan, not an HTML parser.
fn icon_links(html: &str) -> Vec<String> {
    let mut touch = Vec::new();
    let mut plain = Vec::new();
    let lower = html.to_lowercase();
    let mut at = 0;
    while let Some(start) = lower[at..].find("<link") {
        let start = at + start;
        let end = lower[start..].find('>').map_or(lower.len(), |e| start + e);
        let tag = &html[start..end];
        let tag_lower = &lower[start..end];
        at = end;
        let Some(rel) = attr(tag_lower, "rel") else { continue };
        let Some(href) = attr(tag, "href") else { continue };
        if rel.contains("apple-touch-icon") {
            touch.push(href);
        } else if rel.split_whitespace().any(|r| r == "icon") {
            plain.push(href);
        }
    }
    touch.into_iter().chain(plain).map(|h| h.replace("&amp;", "&")).collect()
}

fn attr(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_lowercase();
    let mut from = 0;
    while let Some(i) = lower[from..].find(name) {
        let i = from + i;
        from = i + name.len();
        // A whole attribute name, not the end of another one ("data-rel").
        if i > 0 && !lower.as_bytes()[i - 1].is_ascii_whitespace() {
            continue;
        }
        let rest = tag[from..].trim_start().strip_prefix('=')?.trim_start();
        let quote = rest.chars().next()?;
        return Some(if quote == '"' || quote == '\'' {
            rest[1..].split(quote).next()?.to_string()
        } else {
            rest.split(|c: char| c.is_whitespace() || c == '>').next()?.to_string()
        });
    }
    None
}

fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |n, (i, b)| n | (u32::from(*b) << (16 - 8 * i)));
        for i in 0..4 {
            out.push(if i <= chunk.len() { ABC[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_icon_links_touch_first() {
        let html = r#"<head><LINK rel="icon" href="/fav.png"><link data-rel="icon" href="/no.png">
            <link href='/apple.png' rel='apple-touch-icon' sizes="180x180"><link rel=stylesheet href=/x.css></head>"#;
        assert_eq!(icon_links(html), ["/apple.png", "/fav.png"]);
    }

    #[test]
    fn resolves_hrefs() {
        let o = origin_of("https://example.com/docs/page?x=1").unwrap();
        assert_eq!(o, "https://example.com");
        assert_eq!(resolve(&o, "https://example.com/docs/page", "/a.png"), "https://example.com/a.png");
        assert_eq!(resolve(&o, "https://example.com/docs/page", "//cdn.x/a.png"), "https://cdn.x/a.png");
        assert_eq!(resolve(&o, "https://example.com/docs/page", "a.png"), "https://example.com/docs/a.png");
        assert_eq!(resolve(&o, "https://example.com", "a.png"), "https://example.com/a.png");
        assert!(origin_of("file:///etc/passwd").is_none());
        assert!(origin_of("javascript:alert(1)").is_none());
    }

    /// Needs the network and macOS: `cargo test -- --ignored live_icons`.
    #[test]
    #[ignore]
    fn live_icons() {
        let site = site_icon("https://github.com").unwrap();
        assert!(site.starts_with("data:image/"), "{}", &site[..40.min(site.len())]);
        if cfg!(target_os = "macos") {
            assert!(app_icon("Terminal").unwrap().starts_with("data:image/png;base64,iVBOR"));
            assert!(app_icon("No Such App 123").is_err());
        }
    }

    #[test]
    fn encodes_base64() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }
}
