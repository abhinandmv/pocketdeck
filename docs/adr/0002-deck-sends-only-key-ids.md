# A Deck sends only Key IDs, never commands

A Deck tells the Agent "Key `<id>` was pressed" and nothing more; the Agent looks up that Key's Action in its own configuration and runs it. Because Actions include running shell commands, letting a Deck send the command itself would turn any paired or impersonated phone on the Wi-Fi into remote code execution on the computer. With IDs only, a stolen Pairing token can at worst press Keys the user already created.

The same reasoning sets how a Deck proves who it is: each Deck has its own token, which it receives once at Pairing and never sends; it answers a fresh challenge with an HMAC that also covers the Link, so nothing it sends can be replayed. Over Wi-Fi the Deck talks TLS to a certificate pinned at Pairing.

## Consequences

- The Agent's configuration is the single source of truth; the Pages a Deck receives are for display only, and their Actions are never trusted back from the Deck.
- "Go to Page" is the one Action a Deck performs itself, since it never touches the computer.
- A Deck may learn *which* live toggle a Key is (`mic`, `speaker`, `playpause`) so it can draw its state, but never how the Agent carries it out, and never error text (which can name commands or URLs).
- Every Deck connection, over USB or Wi-Fi, must prove it holds its token; USB is not trusted just because it is a cable.
- One token per Deck, so "Forget" cuts off a lost phone without re-pairing the others.
- The now-playing card on Ambient (#19) is the one other thing a Deck can ask for: `music {control}`, where `control` is one of a fixed list (play/pause, next, previous, shuffle, repeat). Like a Key ID, it names something the Agent already knows how to do; the Agent picks the music app itself and ignores anything off the list.
