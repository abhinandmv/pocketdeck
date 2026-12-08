// What the Agent sends the window as its `status` event (lib.rs `Status`). No secrets in here.

export type Link = "usb" | "wifi";

export type Status = {
  paired: { id: string; name: string }[];
  connected: { deck: string; link: Link }[];
  phones: string[];
  wifi_on: boolean;
  wifi_error: string | null;
  adb_error: string | null;
  server_error: string | null;
  errors: { at: number; key: string; error: string }[];
  ambient: Record<
    string,
    {
      have: string[];
      selected: string[];
      settings: AmbientSettings | null;
      app_version: string | null;
    }
  >;
  updates: {
    available: string | null;
    notes: string | null;
    checked_at: number | null;
    error: string | null;
    busy: string | null;
    auto: boolean;
  };
};

/** A phone's Ambient settings (media.rs `AmbientSettings`). The phone takes only the choices below. */
export type AmbientSettings = {
  mode: "auto" | "keysOnly" | "ambientOnly";
  idleMinutes: number;
  rotateSeconds: number;
  clock: boolean;
  clockStyle: "thin" | "bold" | "condensed" | "serif" | "mono";
  /** The now-playing card; with `clock` it makes the Show choice. */
  music: boolean;
};

export const CLOCK_STYLES: [AmbientSettings["clockStyle"], string][] = [
  ["thin", "Thin"],
  ["bold", "Bold"],
  ["condensed", "Condensed"],
  ["serif", "Serif"],
  ["mono", "Mono"],
];

export const IDLE_CHOICES = [1, 2, 5, 10, 30];
export const ROTATE_CHOICES = [0, 30, 60, 300, 1800];

/** How a phone is connected right now; USB wins when it's on both. */
export function linkOf(status: Status, deckId: string): Link | undefined {
  const links = status.connected
    .filter((c) => c.deck === deckId)
    .map((c) => c.link);
  return links.includes("usb") ? "usb" : links[0];
}

export function linkText(link: Link | undefined): string {
  return link === "usb"
    ? "Connected over USB"
    : link === "wifi"
      ? "Connected over Wi-Fi"
      : "Not connected";
}
