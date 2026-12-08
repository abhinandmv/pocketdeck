//! WebSocket server that Decks connect to. See docs/protocol.md.

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tauri::AppHandle;
use tokio::{net::TcpListener, time::timeout};
use tokio_tungstenite::tungstenite::Message;

pub const PORT: u16 = 47321;

/// Listens on localhost only: USB Decks arrive here through `adb reverse`.
pub async fn serve(app: AppHandle, token: String) {
    let listener = match TcpListener::bind(("127.0.0.1", PORT)).await {
        Ok(l) => l,
        Err(e) => {
            crate::update(&app, |s| s.server_error = Some(format!("Can't listen on port {PORT}: {e}")));
            return;
        }
    };
    loop {
        let Ok((tcp, _)) = listener.accept().await else { continue };
        let (app, token) = (app.clone(), token.clone());
        tauri::async_runtime::spawn(async move {
            let Ok(mut ws) = tokio_tungstenite::accept_async(tcp).await else { return };

            // The first message must be a valid hello, or the socket is dropped (ADR 0002).
            let first = timeout(Duration::from_secs(5), ws.next()).await;
            let Ok(Some(Ok(Message::Text(text)))) = first else { return };
            if !hello_ok(&text, &token) {
                let _ = ws.close(None).await;
                return;
            }
            if ws.send(Message::text(r#"{"type":"pages","pages":[]}"#)).await.is_err() {
                return;
            }

            crate::update(&app, |s| s.decks += 1);
            // The Deck pings every 5 s; 15 s of silence means the cable was pulled.
            while let Ok(Some(Ok(msg))) = timeout(Duration::from_secs(15), ws.next()).await {
                if msg.is_close() {
                    break;
                }
            }
            crate::update(&app, |s| s.decks -= 1);
        });
    }
}

fn hello_ok(text: &str, token: &str) -> bool {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else { return false };
    v["type"] == "hello" && v["token"].as_str().is_some_and(|t| same(t.as_bytes(), token.as_bytes()))
}

/// Constant-time comparison so the token can't be guessed byte by byte from response timing.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[cfg(test)]
mod tests {
    use super::hello_ok;

    #[test]
    fn hello_needs_the_right_token() {
        assert!(hello_ok(r#"{"type":"hello","token":"abc","deckId":"d"}"#, "abc"));
        assert!(!hello_ok(r#"{"type":"hello","token":"abd"}"#, "abc"));
        assert!(!hello_ok(r#"{"type":"hello","token":"ab"}"#, "abc"));
        assert!(!hello_ok(r#"{"type":"hello"}"#, "abc"));
        assert!(!hello_ok(r#"{"type":"press","token":"abc"}"#, "abc"));
        assert!(!hello_ok("not json", "abc"));
    }
}
