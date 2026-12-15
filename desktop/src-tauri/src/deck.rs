//! Deck connections, over either Link. See docs/protocol.md.

use std::{net::IpAddr, sync::Arc, time::Duration};

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tauri::{AppHandle, Manager};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    net::TcpListener,
    sync::{broadcast, mpsc, watch},
    time::timeout,
};
use tokio_rustls::TlsAcceptor;
use tokio_tungstenite::tungstenite::{
    Message,
    handshake::server::{ErrorResponse, Request, Response},
    http::StatusCode,
    protocol::WebSocketConfig,
};

use crate::{
    actions,
    agent::{Agent, Link, random_hex},
    media::{self, Links},
    music,
    pages::Pages,
    system::Muted,
};

pub const USB_PORT: u16 = 47321;
pub const WIFI_PORT: u16 = 47322;
const MAX_MESSAGE: usize = 64 * 1024;
const HANDSHAKE: Duration = Duration::from_secs(5);

/// Localhost only: USB Decks arrive here through `adb reverse`.
pub async fn serve_usb(app: AppHandle) {
    let listener = match TcpListener::bind(("127.0.0.1", USB_PORT)).await {
        Ok(l) => l,
        Err(e) => {
            crate::update(&app, |s| {
                s.server_error = Some(format!("Can't listen on port {USB_PORT}: {e}"))
            });
            return;
        }
    };
    loop {
        let Ok((tcp, _)) = listener.accept().await else {
            continue;
        };
        tauri::async_runtime::spawn(handle(tcp, Link::Usb, app.clone()));
    }
}

/// The Wi-Fi listener, reachable by anyone on the network: TLS first, then the same handling.
pub async fn serve_wifi(app: AppHandle, listener: TcpListener, tls: TlsAcceptor) {
    loop {
        let Ok((tcp, _)) = listener.accept().await else {
            continue;
        };
        let (app, tls) = (app.clone(), tls.clone());
        tauri::async_runtime::spawn(async move {
            if let Ok(Ok(stream)) = timeout(HANDSHAKE, tls.accept(tcp)).await {
                handle(stream, Link::Wifi, app).await;
            }
        });
    }
}

async fn handle<S: AsyncRead + AsyncWrite + Unpin>(stream: S, link: Link, app: AppHandle) {
    // Browsers always send Origin and a Deck never does, so web pages can't use this socket.
    let no_browsers = |req: &Request, resp: Response| {
        if req.headers().contains_key("origin") {
            let mut refuse = ErrorResponse::new(None);
            *refuse.status_mut() = StatusCode::FORBIDDEN;
            Err(refuse)
        } else {
            Ok(resp)
        }
    };
    let config = WebSocketConfig::default()
        .max_message_size(Some(MAX_MESSAGE))
        .max_frame_size(Some(MAX_MESSAGE));
    let accepted = timeout(
        HANDSHAKE,
        tokio_tungstenite::accept_hdr_async_with_config(stream, no_browsers, Some(config)),
    )
    .await;
    let Ok(Ok(mut ws)) = accepted else { return };

    let agent = app.state::<Arc<Agent>>().inner().clone();
    let nonce = random_hex(16);
    let challenge = json!({ "type": "challenge", "nonce": nonce, "agentId": agent.id });
    if ws.send(Message::text(challenge.to_string())).await.is_err() {
        return;
    }
    let Ok(Some(Ok(Message::Text(text)))) = timeout(HANDSHAKE, ws.next()).await else {
        return;
    };
    let Some((deck_id, reply)) = authenticate(&agent, link, &nonce, &text) else {
        // A Deck this computer forgot: say so, so it drops this computer from its list (#44).
        if is_forgotten_hello(&agent, &text) {
            let _ = ws.send(Message::text(forgotten(&agent))).await;
        }
        let _ = ws.close(None).await;
        return;
    };
    if let Some(reply) = reply {
        crate::update(&app, |s| s.paired = agent.paired());
        if ws.send(Message::text(reply)).await.is_err() {
            return;
        }
    }
    let pages = app.state::<Arc<Pages>>().inner().clone();
    // Subscribed before the first send, so a save made in between isn't missed.
    let mut saved = app.state::<broadcast::Sender<()>>().subscribe();
    if ws.send(Message::text(pages.deck_message())).await.is_err() {
        return;
    }
    let (results_tx, mut results) = mpsc::channel::<String>(16);
    let mut muted = app.state::<watch::Sender<Option<Muted>>>().subscribe();
    let initial = *muted.borrow_and_update(); // copied out: the borrow can't be held across await
    if let Some(state) = initial {
        if ws.send(Message::text(state_message(state))).await.is_err() {
            return;
        }
    }

    // What's playing, for Ambient's card. The cover art goes once per track per connection.
    let mut playing = app.state::<music::Watch>().subscribe();
    let mut sent_art: Option<String> = None;
    let mut now_playing = |p: &music::Playing| {
        let key = p.track.as_ref().map(|t| format!("{}:{}", t.app, t.id));
        let with_art = key.is_some() && key != sent_art;
        if with_art {
            sent_art = key;
        }
        music::message(p, with_art)
    };
    let first = now_playing(&playing.borrow_and_update().clone());
    if ws.send(Message::text(first)).await.is_err() {
        return;
    }
    // The latest phone app, if a check found one: the phone's ⚙ sheet shows it when it's newer.
    let phone_app = app.state::<std::sync::Mutex<crate::Status>>().lock().unwrap().updates.phone_app.clone();
    if let Some(version) = phone_app {
        if ws.send(Message::text(crate::updates::app_update_message(&version))).await.is_err() {
            return;
        }
    }

    // Anything else that needs this socket (media transfers) queues here. Short, so a big
    // transfer waits for the socket instead of piling up in memory.
    let (out_tx, mut outgoing) = mpsc::channel::<Message>(4);
    app.state::<Links>()
        .lock()
        .unwrap()
        .insert(deck_id.clone(), out_tx.clone());

    let conn = crate::Conn {
        deck: deck_id.clone(),
        link,
    };
    crate::update(&app, |s| s.connected.push(conn.clone()));
    // The Deck pings every 5 s; 15 s without hearing from it means the Link is gone. A deadline
    // only the Deck moves, so a busy outgoing transfer can't keep a dead Link open.
    let quiet = tokio::time::sleep(Duration::from_secs(15));
    tokio::pin!(quiet);
    loop {
        tokio::select! {
            () = &mut quiet => break,
            msg = ws.next() => {
                let Some(Ok(msg)) = msg else { break };
                quiet.as_mut().reset(tokio::time::Instant::now() + Duration::from_secs(15));
                let wifi_off = link == Link::Wifi && !crate::wifi_on(&app);
                if !agent.is_paired(&deck_id) {
                    // Forgotten while connected: tell it before closing (#44).
                    let _ = ws.send(Message::text(forgotten(&agent))).await;
                    break;
                }
                if msg.is_close() || wifi_off {
                    break;
                }
                let Ok(text) = msg.to_text() else { continue };
                if let Some(key_id) = press_of(text) {
                    tauri::async_runtime::spawn(press(app.clone(), pages.clone(), key_id, results_tx.clone()));
                } else if let Ok(msg) = serde_json::from_str::<Value>(text) {
                    if msg["type"] == "mediaDone" {
                        media::done(&app, &msg);
                    } else if msg["type"] == "music" {
                        // A tap on Ambient's now-playing card: one of a fixed list, for the
                        // app on the card (ADR 0002).
                        let control = msg["control"].as_str().unwrap_or_default();
                        let on = playing.borrow().track.as_ref().map(|t| t.app.clone());
                        if let (Some(on), true) = (on, music::CONTROLS.contains(&control)) {
                            let (app, control) = (app.clone(), control.to_string());
                            tauri::async_runtime::spawn_blocking(move || {
                                if let Err(e) = music::control(&on, &control) {
                                    crate::log_error(&app, format!("Now playing: {control}"), e);
                                }
                            });
                        }
                    } else if msg["type"] == "library" {
                        let report = media::parse_report(&msg);
                        crate::update(&app, |s| s.set_ambient(&deck_id, Some(report)));
                        // Back after a send was cut off: send the rest now.
                        media::retry(&app, &deck_id);
                    }
                }
            }
            Some(out) = outgoing.recv() => {
                // A stalled socket fails the send rather than hanging the loop.
                if !matches!(timeout(Duration::from_secs(30), ws.send(out)).await, Ok(Ok(()))) {
                    break;
                }
            }
            // Lagging behind just means several saves happened; the current Pages cover them all.
            _ = saved.recv() => {
                if ws.send(Message::text(pages.deck_message())).await.is_err() {
                    break;
                }
            }
            Ok(()) = playing.changed() => {
                let msg = now_playing(&playing.borrow_and_update().clone());
                if ws.send(Message::text(msg)).await.is_err() {
                    break;
                }
            }
            Ok(()) = muted.changed() => {
                let state = *muted.borrow_and_update();
                if let Some(state) = state {
                    if ws.send(Message::text(state_message(state))).await.is_err() {
                        break;
                    }
                }
            }
            Some(result) = results.recv() => {
                if ws.send(Message::text(result)).await.is_err() {
                    break;
                }
            }
        }
    }
    let _ = ws.close(None).await;
    {
        // Only our own entry: a newer connection for this Deck may already have replaced it.
        let state = app.state::<Links>();
        let mut links = state.lock().unwrap();
        if links
            .get(&deck_id)
            .is_some_and(|tx| tx.same_channel(&out_tx))
        {
            links.remove(&deck_id);
        }
    }
    crate::update(&app, |s| {
        if let Some(i) = s.connected.iter().position(|c| *c == conn) {
            s.connected.remove(i);
        }
        // Its report goes stale once the Deck is gone, unless it's still here on the other Link.
        if !s.connected.iter().any(|c| c.deck == deck_id) {
            s.set_ambient(&deck_id, None);
        }
    });
}

fn state_message(muted: Muted) -> String {
    json!({ "type": "state", "muted": muted }).to_string()
}

/// The Key ID from a `press` message. A Deck can only name a Key; what it does is looked up here.
fn press_of(text: &str) -> Option<String> {
    let msg: Value = serde_json::from_str(text).ok()?;
    if msg["type"] != "press" {
        return None;
    }
    msg["keyId"]
        .as_str()
        .filter(|id| id.len() <= 64)
        .map(String::from)
}

async fn press(app: AppHandle, pages: Arc<Pages>, key_id: String, results: mpsc::Sender<String>) {
    let key = pages.key(&key_id);
    let result = match key.clone() {
        None => Err("That Key no longer exists.".to_string()),
        Some(k) => {
            let app = app.clone();
            tauri::async_runtime::spawn_blocking(move || actions::run(&app, &k.action))
                .await
                .unwrap_or_else(|_| Err("The Action crashed.".into()))
        }
    };
    if key.as_ref().is_some_and(|k| {
        matches!(
            k.action,
            crate::pages::Action::MuteMic | crate::pages::Action::MuteSpeaker
        )
    }) {
        crate::refresh_muted(&app).await; // show the new state now, not at the next check
    }
    if let Err(error) = &result {
        let name = key
            .map(|k| if k.label.is_empty() { k.icon } else { k.label })
            .unwrap_or_default();
        crate::log_error(&app, name, error.clone());
    }
    // Only whether it worked: error text names the command or URL, which the Deck must not learn.
    let reply = json!({ "type": "result", "keyId": key_id, "ok": result.is_ok() });
    let _ = results.send(reply.to_string()).await;
}

/// Accepts a `hello` with a valid proof, or a `pair` with a valid code (answered with `paired`).
fn authenticate(
    agent: &Agent,
    link: Link,
    nonce: &str,
    text: &str,
) -> Option<(String, Option<String>)> {
    let msg: Value = serde_json::from_str(text).ok()?;
    let deck_id = msg["deckId"].as_str()?;
    match msg["type"].as_str()? {
        "hello" => agent
            .verify(deck_id, link, nonce, msg["proof"].as_str()?)
            .then(|| (deck_id.to_string(), None)),
        "pair" => {
            let name = msg["name"].as_str().unwrap_or("Deck");
            let token = agent.pair(msg["code"].as_str()?, link, deck_id, name)?;
            // Wi-Fi details too, so a Deck paired over USB can fall back to Wi-Fi without a QR code.
            let paired = json!({
                "type": "paired",
                "token": token,
                "agentId": agent.id,
                "fingerprint": agent.fingerprint,
                "host": lan_ip().map(|ip| ip.to_string()),
                "wifiPort": WIFI_PORT,
                // For the phone's list of computers it can switch between.
                "computer": computer_name(),
            });
            Some((deck_id.to_string(), Some(paired.to_string())))
        }
        _ => None,
    }
}

/// This computer's name as its owner knows it ("Abhinav's MacBook Air", "KIRITO").
fn computer_name() -> Option<String> {
    if cfg!(windows) {
        return std::env::var("COMPUTERNAME").ok();
    }
    let mut c = crate::adb::hidden(if cfg!(target_os = "macos") { "scutil" } else { "hostname" });
    if cfg!(target_os = "macos") {
        c.args(["--get", "ComputerName"]);
    }
    let out = c.output().ok()?;
    let name = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (out.status.success() && !name.is_empty()).then_some(name)
}

/// Tells a Deck this computer forgot it. It names the computer, which the Deck checks it can trust.
fn forgotten(agent: &Agent) -> String {
    json!({ "type": "forgotten", "agentId": agent.id }).to_string()
}

/// A `hello` from a Deck this computer has no pairing for (forgotten, or never paired).
fn is_forgotten_hello(agent: &Agent, text: &str) -> bool {
    let Ok(msg) = serde_json::from_str::<Value>(text) else { return false };
    msg["type"] == "hello" && msg["deckId"].as_str().is_some_and(|id| !agent.is_paired(id))
}

/// The address other devices on the network reach this computer at. Connecting a UDP
/// socket sends nothing; it only asks the OS which interface it would route through.
pub fn lan_ip() -> Option<IpAddr> {
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("8.8.8.8:80").ok()?;
    socket.local_addr().ok().map(|a| a.ip())
}

#[cfg(test)]
mod tests {
    use super::{authenticate, forgotten, is_forgotten_hello};
    use crate::agent::{
        Link,
        tests::{sign, temp_agent},
    };

    #[test]
    fn pair_then_hello() {
        let agent = temp_agent();
        let code = agent.issue_code(Link::Usb);
        let pair = format!(r#"{{"type":"pair","code":"{code}","deckId":"d1","name":"Phone"}}"#);
        let (id, reply) = authenticate(&agent, Link::Usb, "n", &pair).unwrap();
        assert_eq!(id, "d1");
        let reply: serde_json::Value = serde_json::from_str(&reply.unwrap()).unwrap();
        let token = reply["token"].as_str().unwrap();
        assert_eq!(reply["fingerprint"], agent.fingerprint.as_str());

        let hello = format!(
            r#"{{"type":"hello","deckId":"d1","proof":"{}"}}"#,
            sign(token, Link::Usb, "n2")
        );
        assert!(authenticate(&agent, Link::Usb, "n2", &hello).is_some());
        assert!(
            authenticate(&agent, Link::Wifi, "n2", &hello).is_none(),
            "USB proof on Wi-Fi"
        );
        assert!(
            authenticate(
                &agent,
                Link::Usb,
                "n2",
                r#"{"type":"hello","deckId":"d1","token":"x"}"#
            )
            .is_none()
        );
        assert!(
            authenticate(&agent, Link::Usb, "n2", r#"{"type":"press","deckId":"d1"}"#).is_none()
        );
        assert!(authenticate(&agent, Link::Usb, "n2", "not json").is_none());
    }

    #[test]
    fn a_forgotten_deck_is_told() {
        let agent = temp_agent();
        let code = agent.issue_code(Link::Usb);
        let pair = format!(r#"{{"type":"pair","code":"{code}","deckId":"d1","name":"Phone"}}"#);
        authenticate(&agent, Link::Usb, "n", &pair).unwrap();
        let hello = r#"{"type":"hello","deckId":"d1","proof":"00"}"#;
        assert!(!is_forgotten_hello(&agent, hello), "still paired: a bad proof isn't a forget");
        agent.forget("d1");
        assert!(is_forgotten_hello(&agent, hello));
        assert!(!is_forgotten_hello(&agent, r#"{"type":"pair","deckId":"d1"}"#));
        assert!(!is_forgotten_hello(&agent, "not json"));
        let told: serde_json::Value = serde_json::from_str(&forgotten(&agent)).unwrap();
        assert_eq!((told["type"].as_str(), told["agentId"].as_str()), (Some("forgotten"), Some(agent.id.as_str())));
    }
}
