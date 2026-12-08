# Deck ↔ Agent protocol (draft)

Status: **draft, not implemented yet.** Terms are defined in [CONTEXT.md](../CONTEXT.md).

## Link

One WebSocket per Deck, carrying JSON text messages. The same protocol runs over both Links:

- **USB**: the Agent runs `adb reverse tcp:<port> tcp:<port>`, so the Deck connects to `ws://127.0.0.1:<port>`.
- **Wi-Fi**: the Deck finds its paired Agent with mDNS (falling back to the last known IP) and connects to `ws://<agent-ip>:<port>`. Off until enabled in the Agent.

When both are available the Deck uses USB. If a Link drops the Deck retries with backoff (up to ~30 s between tries) and never asks to pair again.

## Pairing

- **USB**: the Agent hands the Deck a token over adb.
- **Wi-Fi**: the Agent shows a QR code holding its ID, IP, port and a one-time pairing code; the Deck trades the code for a token.

Every connection starts with `hello` carrying that token. A connection without a valid token, on either Link, is closed ([ADR 0002](adr/0002-deck-sends-only-key-ids.md)).

## Messages

| Direction | Type | Meaning |
|---|---|---|
| Deck → Agent | `hello` | `{deckId, token, appVersion}` |
| Agent → Deck | `pages` | All Pages and Keys to display. Sent after `hello` and on every save. Display data only, never Actions. |
| Deck → Agent | `press` | `{keyId}`. The **only** way a Deck asks for something to happen. |
| Agent → Deck | `result` | `{keyId, ok, error?}`. The Deck flashes the Key red when `ok` is false. |
| Agent → Deck | `ambientMedia` | A file for the Deck to keep as Ambient media. |
| Agent → Deck | `settings` | Display mode (Deck only, Ambient only, Auto) and idle timeout, saved on the Deck. |

"Go to Page" Keys are handled on the Deck and never sent as `press`.
