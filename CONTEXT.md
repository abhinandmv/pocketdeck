# PocketDeck

An old Android phone turned into a touch panel of programmable buttons for a computer, or into a decorative ambient display.

## Devices

**Deck**:
An Android phone running the phone app, paired with an Agent.
_Avoid_: Client, phone app, stream deck

**Agent**:
The desktop app on the computer that holds the configuration and carries out Actions.
_Avoid_: Server, host, daemon, desktop client

**Pairing**:
The one-time trust established between a Deck and an Agent, over USB or by scanning a QR code over Wi-Fi.
_Avoid_: Login, registration

**Link**:
The current path between a paired Deck and its Agent: USB or Wi-Fi. USB is preferred when both are available.
_Avoid_: Connection type, transport, channel

## Layout

**Page**:
One grid of Keys, with its own number of rows and columns.
_Avoid_: Screen, profile, layout

**Key**:
One cell on a Page, showing a label, an icon and a colour, that triggers an Action when pressed.
_Avoid_: Button, tile, shortcut

**Action**:
What the Agent does when a Key is pressed: send a hotkey, launch an app, open a URL or run a shell command.
_Avoid_: Command, macro, shortcut

## Display modes

**Deck mode**:
The Deck shows the current Page's Keys.
_Avoid_: Control mode, button mode

**Ambient mode**:
The Deck shows full-screen decorative media (a video loop, GIF or image) instead of Keys.
_Avoid_: Live wallpaper, screensaver, idle mode

**Ambient media**:
A picture, GIF or video that Ambient mode can show.
_Avoid_: Wallpaper, background

**Media library**:
The Ambient media one device keeps. The Agent's is everything added on the computer, kept until deleted there; a Deck's is what the Agent sent it, kept while it's in the Ambient selection.
_Avoid_: Gallery, uploads, set

**Ambient selection**:
The items in a Deck's Media library that its Ambient mode shows; chosen on the Agent, kept by the Deck while the Agent is away.
_Avoid_: Playlist, active set, wallpaper
