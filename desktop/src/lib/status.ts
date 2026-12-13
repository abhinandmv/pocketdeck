// What the Agent sends the window as its `status` event (lib.rs `Status`). No secrets in here.

export type Link = "usb" | "wifi";

export type Status = {
  paired: { id: string; name: string }[];
  connected: { deck: string; link: Link }[];
  phones: string[];
  wifi_on: boolean;
  wifi_error: string | null;
  adb_error: string | null;
  /** Downloading Google's adb, for a computer that has none. */
  adb_fetching: boolean;
  /** USB uses the adb PocketDeck downloaded. */
  adb_downloaded: boolean;
  server_error: string | null;
  errors: { at: number; key: string; error: string }[];
  ambient: Record<
    string,
    {
      have: string[];
      selected: string[];
      settings: AmbientSettings | null;
      app_version: string | null;
      /** The phone's screen, landscape, in dp. */
      screen: [number, number] | null;
    }
  >;
  updates: {
    available: string | null;
    notes: string | null;
    checked_at: number | null;
    error: string | null;
    busy: string | null;
    auto: boolean;
    /** The phone app version in the latest release. */
    phone_app: string | null;
    phone_busy: string | null;
    phone_errors: string[];
    /** Model names of phones on USB with no PocketDeck app. */
    phones_without_app: string[];
  };
  /** macOS privacy permissions (permissions.rs). */
  permissions: {
    /** A permission an update broke (the popup offers Start over). */
    problem: "accessibility" | "automation" | null;
    accessibility: boolean | null;
  };
};

/** What each permission is for, in the popup and Settings. */
export const PERMISSION_TEXT = {
  accessibility: { name: "Accessibility", for: "press hotkeys and media keys" },
  automation: { name: "Automation", for: "see what Spotify or Music is playing" },
} as const;

/** A phone's Ambient settings (media.rs `AmbientSettings`). The phone takes only the choices below. */
export type AmbientSettings = {
  mode: "auto" | "keysOnly" | "ambientOnly";
  idleMinutes: number;
  rotateSeconds: number;
  clock: boolean;
  clockStyle: "thin" | "bold" | "condensed" | "serif" | "mono";
  /** The now-playing card; with `clock` it makes the Show choice. */
  music: boolean;
  /** Where the clock and the card sit. Missing from phones that can't place them. */
  clockAt?: Spot;
  musicAt?: Spot;
  /** Their sizes in percent (50 to 200, steps of 10). Missing from phones that can't size them. */
  clockScale?: number;
  musicScale?: number;
  /** The music card's buttons. Missing from phones that can't hide them. */
  musicControls?: boolean;
};

/** The 9 spots on Ambient, in reading order (a 3 × 3 grid). */
export const SPOTS = ["topLeft", "top", "topRight", "left", "center", "right", "bottomLeft", "bottom", "bottomRight"] as const;
export type Spot = (typeof SPOTS)[number];
export const SPOT_NAMES: Record<Spot, string> = {
  topLeft: "top left", top: "top", topRight: "top right",
  left: "left", center: "middle", right: "right",
  bottomLeft: "bottom left", bottom: "bottom", bottomRight: "bottom right",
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

/** Whether version `a` is newer than `b` (updates.rs `newer`): unreadable counts as not newer. */
export function newer(a: string | null | undefined, b: string | null | undefined): boolean {
  const parse = (v: string | null | undefined) => {
    const parts = v?.split("-")[0].split(".").map(Number);
    return parts?.length === 3 && parts.every(Number.isInteger) ? parts : null;
  };
  const [x, y] = [parse(a), parse(b)];
  if (!x || !y) return false;
  const i = x.findIndex((n, i) => n !== y[i]);
  return i >= 0 && x[i] > y[i];
}

/** The phone app version phone `deckId` can update to, if it runs an older one. */
export function phoneUpdate(status: Status, deckId: string): string | null {
  const latest = status.updates.phone_app;
  return newer(latest, status.ambient[deckId]?.app_version) ? latest : null;
}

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
