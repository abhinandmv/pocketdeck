//! Icons for the editor: an installed app's own icon, or a website's tab icon. Both come back
//! as `data:` URLs; the editor shrinks them to the 128×128 PNG a Key stores.

use std::{io, net::IpAddr, process::Command, sync::Arc, time::Duration};

use tokio_rustls::rustls::crypto::ring;
use ureq::{
    config::Config,
    http::Uri,
    unversioned::{
        resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver},
        transport::{DefaultConnector, NextTimeout},
    },
};

const MAX_PAGE: u64 = 1024 * 1024;
const MAX_ICON: u64 = 512 * 1024;

/// Asks the system for the icon of an app, given its path or the name `open -a` (macOS) or
/// `start` (Windows) takes.
pub fn app_icon(app: &str) -> Result<String, String> {
    #[cfg(windows)]
    return win::app_icon_png(app).map(|png| format!("data:image/png;base64,{}", base64(&png)));
    #[allow(unreachable_code)]
    if !cfg!(target_os = "macos") {
        return Err("App icons only work on macOS and Windows so far.".into());
    }
    // The app name goes in as an argument, never into the script text.
    const SCRIPT: &str = r#"
        ObjC.import("AppKit");
        function run(argv) {
            const ws = $.NSWorkspace.sharedWorkspace;
            // A picked file is a full path; a typed name is looked up like `open -a` does.
            const path = argv[0].startsWith("/") ? $(argv[0]) : ws.fullPathForApplication(argv[0]);
            if (!path.js || !$.NSFileManager.defaultManager.fileExistsAtPath(path)) return "";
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

/// Windows hands icons over as premultiplied BGRA; PNG wants straight RGBA. An old icon with
/// no alpha at all comes back fully transparent, so it's made opaque instead.
#[cfg_attr(not(windows), allow(dead_code))]
fn bgra_to_rgba(px: &mut [u8]) {
    let opaque = px.chunks_exact(4).all(|p| p[3] == 0);
    for p in px.chunks_exact_mut(4) {
        p.swap(0, 2);
        if opaque {
            p[3] = 255;
        } else if p[3] > 0 && p[3] < 255 {
            let a = u16::from(p[3]);
            for c in &mut p[..3] {
                *c = (u16::from(*c) * 255 / a).min(255) as u8;
            }
        }
    }
}

/// Windows: the app's icon as File Explorer shows it, from the Shell.
#[cfg(windows)]
mod win {
    use std::path::Path;

    use windows::{
        core::{HSTRING, Interface, PCWSTR},
        Win32::{
            Foundation::SIZE,
            Graphics::Gdi::{
                BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits,
                GetObjectW, HGDIOBJ, ReleaseDC,
            },
            Storage::FileSystem::SearchPathW,
            System::{
                Com::{COINIT_MULTITHREADED, CoInitializeEx},
                Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW},
            },
            UI::Shell::{IShellItem, IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_ICONONLY},
        },
    };

    const SIZE_PX: i32 = 256;

    pub fn app_icon_png(app: &str) -> Result<Vec<u8>, String> {
        let path = find(app).ok_or_else(|| format!("Couldn't find an app called \"{app}\"."))?;
        let (w, h, mut px) =
            icon_pixels(&path).map_err(|e| format!("Couldn't read the icon of \"{app}\" ({e})."))?;
        super::bgra_to_rgba(&mut px);
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, w, h);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .and_then(|mut wr| wr.write_image_data(&px))
            .map_err(|e| e.to_string())?;
        Ok(out)
    }

    /// A picked file as it is; a typed name the way `start` finds it: App Paths, then PATH.
    fn find(app: &str) -> Option<String> {
        if Path::new(app).is_file() {
            return Some(app.to_string());
        }
        let exe = if app.to_lowercase().ends_with(".exe") { app.to_string() } else { format!("{app}.exe") };
        app_path(&exe).or_else(|| search_path(&exe))
    }

    /// `HKCU`/`HKLM\…\App Paths\<exe>`, where installers register apps `start` can open by name.
    fn app_path(exe: &str) -> Option<String> {
        let key = HSTRING::from(format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{exe}"));
        [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter().find_map(|root| {
            let mut buf = [0u16; 1024];
            let mut len = (buf.len() * 2) as u32;
            // SAFETY: buf and len describe a writable buffer of len bytes; REG_EXPAND_SZ is expanded.
            let ok = unsafe {
                RegGetValueW(root, &key, PCWSTR::null(), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut len))
            }
            .is_ok();
            if !ok {
                return None;
            }
            let s = String::from_utf16_lossy(&buf[..(len as usize / 2).saturating_sub(1)]);
            let s = s.trim().trim_matches('"').to_string();
            Path::new(&s).is_file().then_some(s)
        })
    }

    fn search_path(exe: &str) -> Option<String> {
        let mut buf = [0u16; 1024];
        // SAFETY: buf is a writable buffer; the result is its length in characters (0: not found).
        let n = unsafe { SearchPathW(PCWSTR::null(), &HSTRING::from(exe), PCWSTR::null(), Some(&mut buf), None) };
        (n > 0 && (n as usize) < buf.len()).then(|| String::from_utf16_lossy(&buf[..n as usize]))
    }

    /// The icon at 256 px as top-down BGRA rows, with its width and height.
    fn icon_pixels(path: &str) -> windows::core::Result<(u32, u32, Vec<u8>)> {
        // SAFETY: COM and GDI calls with live handles; the bitmap is deleted and the DC released
        // on every path. COM stays initialized on this blocking-pool thread (see system.rs).
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None)?;
            let bitmap = item
                .cast::<IShellItemImageFactory>()?
                .GetImage(SIZE { cx: SIZE_PX, cy: SIZE_PX }, SIIGBF_ICONONLY)?;
            let mut info = BITMAP::default();
            GetObjectW(HGDIOBJ(bitmap.0), size_of::<BITMAP>() as i32, Some((&raw mut info).cast()));
            let (w, h) = (info.bmWidth.max(0) as u32, info.bmHeight.unsigned_abs());
            let mut header = BITMAPINFO::default();
            header.bmiHeader = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32), // negative: rows top to bottom, as PNG has them
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            };
            let mut px = vec![0u8; (w * h * 4) as usize];
            let dc = GetDC(None);
            let rows = GetDIBits(dc, bitmap, 0, h, Some(px.as_mut_ptr().cast()), &mut header, DIB_RGB_COLORS);
            ReleaseDC(None, dc);
            let _ = DeleteObject(HGDIOBJ(bitmap.0));
            if w == 0 || rows != h as i32 {
                return Err(windows::core::Error::from_thread());
            }
            Ok((w, h, px))
        }
    }
}

/// Fetches a site's own icon: the Apple touch icon (big, so sharp on a Key), else the
/// `<link rel=icon>`, else `/favicon.ico`. Only the site itself is asked.
pub fn site_icon(url: &str) -> Result<String, String> {
    let origin =
        origin_of(url).ok_or("Icons need a web address starting with http:// or https://.")?;
    // Only a site the user typed as local (a local IP, localhost, *.local) may use the local
    // network. Any other site can't steer us there: not by its icon links, its redirects, or
    // what its name resolves to.
    let agent = client(!typed_as_local(&origin));
    let page =
        fetch(&agent, url, MAX_PAGE).map(|(_, body)| String::from_utf8_lossy(&body).into_owned());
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

/// A public `https://` image (e.g. Spotify's cover art) as a `data:` URL, with the same
/// protections as site icons: no local addresses, no proxy, a size limit.
pub fn image_data_url(url: &str) -> Result<String, String> {
    if !url.starts_with("https://") {
        return Err("Only https:// images are fetched.".into());
    }
    let (kind, bytes) = fetch(&client(true), url, MAX_ICON * 2)?;
    if !kind.starts_with("image/") || bytes.is_empty() {
        return Err("That isn't an image.".into());
    }
    Ok(format!("data:{kind};base64,{}", base64(&bytes)))
}

const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);

pub(crate) fn client(public_only: bool) -> ureq::Agent {
    client_with_timeout(public_only, Duration::from_secs(6))
}

/// [`client`] with a longer `timeout`, for big downloads (the phone app).
pub(crate) fn client_with_timeout(public_only: bool, timeout: Duration) -> ureq::Agent {
    // The same crypto as the Wi-Fi listener, so there's one TLS stack to build (no C toolchain).
    #[allow(deprecated)]
    let tls = ureq::tls::TlsConfig::builder()
        .unversioned_rustls_crypto_provider(Arc::new(ring::default_provider()))
        .build();
    let config = ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(timeout))
        // Shared out over the host's addresses (about half to the first), so one dead GitHub
        // address costs seconds, not half of a 10-minute download (#32).
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .max_redirects(5)
        // Never through a proxy: the Guard would then check the proxy's address, not the
        // site's, and the proxy would connect anywhere (#1). Icons are skipped on proxy-only networks.
        .proxy(None)
        .build();
    let resolver = Guard {
        public_only,
        inner: DefaultResolver::default(),
    };
    ureq::Agent::with_parts(config, DefaultConnector::new(), resolver)
}

/// Resolves names as usual, then refuses local addresses. The connection goes to exactly the
/// addresses checked here (for every redirect too), so a DNS answer can't change in between.
#[derive(Debug)]
struct Guard {
    public_only: bool,
    inner: DefaultResolver,
}

impl Resolver for Guard {
    fn resolve(
        &self,
        uri: &Uri,
        config: &Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let addrs = self.inner.resolve(uri, config, timeout)?;
        if self.public_only && addrs.iter().any(|a| is_local(a.ip())) {
            return Err(ureq::Error::Io(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "skipped an address on this computer or the local network",
            )));
        }
        Ok(addrs)
    }
}

fn fetch(agent: &ureq::Agent, url: &str, limit: u64) -> Result<(String, Vec<u8>), String> {
    let mut response = agent.get(url).call().map_err(|e| e.to_string())?;
    let kind = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .map(|v| v.split(';').next().unwrap_or("").trim().to_lowercase())
        .unwrap_or_default();
    let body = response
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()
        .map_err(|e| e.to_string())?;
    Ok((kind, body))
}

/// Whether the address the user typed is itself local. Decided from the text alone, never from
/// DNS, so a public name that resolves to 127.0.0.1 doesn't count as local.
fn typed_as_local(origin: &str) -> bool {
    let host_port = origin.split_once("://").map_or(origin, |(_, h)| h);
    let host_port = host_port.rsplit_once('@').map_or(host_port, |(_, h)| h); // no user@host tricks
    let host = match host_port.strip_prefix('[') {
        Some(rest) => rest.split(']').next().unwrap_or(""), // [IPv6]:port
        None => host_port.split(':').next().unwrap_or(""),
    }
    .to_lowercase();
    host.parse::<IpAddr>().is_ok_and(is_local)
        || host == "localhost"
        || host.ends_with(".localhost")
        || host.ends_with(".local")
}

/// Loopback, private, link-local, carrier-grade NAT, multicast, unspecified: anything that isn't
/// "somewhere on the internet".
fn is_local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
                || (a == 100 && (64..128).contains(&b))
                || a == 0
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_local(IpAddr::V4(v4));
            }
            let first = v6.segments()[0];
            v6.is_loopback() || v6.is_unspecified() || v6.is_multicast()
                || (first & 0xfe00) == 0xfc00 // unique local
                || (first & 0xffc0) == 0xfe80 // link-local
        }
    }
}

/// `https://example.com` from `https://example.com/a/b?c`.
fn origin_of(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let host = rest
        .split(['/', '?', '#'])
        .next()
        .filter(|h| !h.is_empty())?;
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
        let base = if path.len() > origin.len() {
            &path[..path.rfind('/').unwrap_or(path.len())]
        } else {
            origin
        };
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
        let Some(rel) = attr(tag_lower, "rel") else {
            continue;
        };
        let Some(href) = attr(tag, "href") else {
            continue;
        };
        if rel.contains("apple-touch-icon") {
            touch.push(href);
        } else if rel.split_whitespace().any(|r| r == "icon") {
            plain.push(href);
        }
    }
    touch
        .into_iter()
        .chain(plain)
        .map(|h| h.replace("&amp;", "&"))
        .collect()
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
            rest.split(|c: char| c.is_whitespace() || c == '>')
                .next()?
                .to_string()
        });
    }
    None
}

pub fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, b)| n | (u32::from(*b) << (16 - 8 * i)));
        for i in 0..4 {
            out.push(if i <= chunk.len() {
                ABC[(n >> (18 - 6 * i) & 63) as usize] as char
            } else {
                '='
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downloads_give_up_on_a_dead_address_quickly() {
        let agent = client_with_timeout(false, Duration::from_secs(600));
        assert_eq!(agent.config().timeouts().connect, Some(CONNECT_TIMEOUT));
        assert!(CONNECT_TIMEOUT <= Duration::from_secs(30));
    }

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
        assert_eq!(
            resolve(&o, "https://example.com/docs/page", "/a.png"),
            "https://example.com/a.png"
        );
        assert_eq!(
            resolve(&o, "https://example.com/docs/page", "//cdn.x/a.png"),
            "https://cdn.x/a.png"
        );
        assert_eq!(
            resolve(&o, "https://example.com/docs/page", "a.png"),
            "https://example.com/docs/a.png"
        );
        assert_eq!(
            resolve(&o, "https://example.com", "a.png"),
            "https://example.com/a.png"
        );
        assert!(origin_of("file:///etc/passwd").is_none());
        assert!(origin_of("javascript:alert(1)").is_none());
    }

    /// Needs the network, and macOS or Windows: `cargo test -- --ignored live_icons`.
    #[test]
    #[ignore]
    fn live_icons() {
        let site = site_icon("https://github.com").unwrap();
        assert!(
            site.starts_with("data:image/"),
            "{}",
            &site[..40.min(site.len())]
        );
        // http → https redirect, followed (and checked) by hand.
        assert!(
            site_icon("http://github.com")
                .unwrap()
                .starts_with("data:image/")
        );
        if cfg!(target_os = "macos") {
            assert!(
                app_icon("Terminal")
                    .unwrap()
                    .starts_with("data:image/png;base64,iVBOR")
            );
            assert!(app_icon("No Such App 123").is_err());
            let by_path = app_icon("/System/Applications/Utilities/Terminal.app").unwrap();
            assert!(by_path.starts_with("data:image/png;base64,iVBOR"));
            assert!(app_icon("/nope/Missing.app").is_err());
        }
        if cfg!(windows) {
            // By name (found on PATH, as `start` finds it) and by path, exe and shortcut alike.
            assert!(app_icon("notepad").unwrap().starts_with("data:image/png;base64,iVBOR"));
            assert!(app_icon(r"C:\Windows\explorer.exe").unwrap().starts_with("data:image/png;base64,iVBOR"));
            assert!(app_icon("No Such App 123").is_err());
        }
    }

    #[test]
    fn local_addresses_are_refused_for_public_sites() {
        for local in [
            "127.0.0.1",
            "10.0.0.1",
            "192.168.1.1",
            "172.16.5.4",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "::1",
            "fd00::1",
            "fe80::1",
            "::ffff:192.168.1.1",
        ] {
            assert!(is_local(local.parse().unwrap()), "{local} should be local");
        }
        for public in ["93.184.216.34", "1.1.1.1", "2606:4700::1111"] {
            assert!(
                !is_local(public.parse().unwrap()),
                "{public} should be public"
            );
        }
        for typed in [
            "http://127.0.0.1",
            "http://192.168.1.10:8123",
            "http://localhost:3000",
            "http://[::1]:3000",
            "http://nas.local",
            "http://app.localhost",
        ] {
            assert!(typed_as_local(typed), "{typed} was typed as local");
        }
        // Decided from the text: a public-looking name counts as public whatever it resolves to.
        for typed in [
            "https://github.com",
            "http://127.0.0.1.nip.io",
            "http://127.0.0.1@evil.com",
            "https://1.1.1.1",
        ] {
            assert!(!typed_as_local(typed), "{typed} isn't local");
        }
    }

    #[test]
    fn icon_fetches_never_use_a_proxy() {
        // HTTPS_PROXY etc. would otherwise be picked up from the environment (#1).
        assert!(client(true).config().proxy().is_none());
        assert!(client(false).config().proxy().is_none());
    }

    #[test]
    fn guard_refuses_local_connections_for_public_sites() {
        // Port 9 has nothing listening: without the guard this fails differently (refused).
        for url in [
            "http://127.0.0.1:9/",
            "http://localhost:9/",
            "http://[::1]:9/",
        ] {
            let err = fetch(&client(true), url, 10).unwrap_err();
            assert!(err.contains("local network"), "{url}: {err}");
            let err = fetch(&client(false), url, 10).unwrap_err();
            assert!(
                !err.contains("local network"),
                "{url} typed as local should be tried: {err}"
            );
        }
    }

    #[test]
    fn windows_icon_pixels_become_straight_rgba() {
        // Premultiplied half-transparent blue (B=100, A=128) and an opaque red, as Windows gives them.
        let mut px = vec![100, 0, 0, 128, 0, 0, 255, 255];
        bgra_to_rgba(&mut px);
        assert_eq!(px, [0, 0, 199, 128, 255, 0, 0, 255]);
        // An old icon with no alpha at all is shown opaque, not invisible.
        let mut old = vec![10, 20, 30, 0, 40, 50, 60, 0];
        bgra_to_rgba(&mut old);
        assert_eq!(old, [30, 20, 10, 255, 60, 50, 40, 255]);
    }

    #[test]
    fn encodes_base64() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }
}
