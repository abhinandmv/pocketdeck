# A Deck sends only Key IDs, never commands

A Deck tells the Agent "Key `<id>` was pressed" and nothing more; the Agent looks up that Key's Action in its own configuration and runs it. Because Actions include running shell commands, letting a Deck send the command itself would turn any paired or impersonated phone on the Wi-Fi into remote code execution on the computer. With IDs only, a stolen Pairing token can at worst press Keys the user already created.

## Consequences

- The Agent's configuration is the single source of truth; the Pages a Deck receives are for display only, and their Actions are never trusted back from the Deck.
- "Go to Page" is the one Action a Deck performs itself, since it never touches the computer.
- Every Deck connection, over USB or Wi-Fi, must present its Pairing token; USB is not trusted just because it is a cable.
