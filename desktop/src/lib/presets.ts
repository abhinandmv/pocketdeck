// Ready-made Keys the editor offers for an empty cell. Picking one fills the form; nothing is
// saved until "Save Key", so each can be tweaked first.

export const isMac = navigator.userAgent.includes("Mac");

type PresetAction =
  | { type: "muteMic" }
  | { type: "muteSpeaker" }
  | { type: "hotkey"; modifiers: string[]; key: string };

export type Preset = { name: string; label: string; icon: string; color: string; action: PresetAction };

const media = (label: string, icon: string, key: string): Preset => ({
  name: label,
  label,
  icon,
  color: "#30363d",
  action: { type: "hotkey", modifiers: [], key },
});

const mac = (name: string, label: string, icon: string, modifiers: string[], key: string): Preset => ({
  name,
  label,
  icon,
  color: "#1f6feb",
  action: { type: "hotkey", modifiers, key },
});

export const PRESET_GROUPS: { title: string; presets: Preset[] }[] = [
  {
    title: "Mute",
    presets: [
      { name: "Mic mute", label: "Mic", icon: "🎙️", color: "#1f6feb", action: { type: "muteMic" } },
      { name: "Sound mute", label: "Sound", icon: "🔊", color: "#2d6a4f", action: { type: "muteSpeaker" } },
    ],
  },
  {
    title: "Media",
    presets: [
      media("Play / Pause", "⏯️", "playpause"),
      media("Next", "⏭️", "next"),
      media("Previous", "⏮️", "previous"),
      media("Volume up", "🔊", "volumeup"),
      media("Volume down", "🔉", "volumedown"),
    ],
  },
  ...(isMac
    ? [
        {
          title: "macOS",
          presets: [
            mac("Screenshot (area)", "Screenshot", "📸", ["cmd", "shift"], "4"),
            mac("Lock screen", "Lock", "🔒", ["ctrl", "cmd"], "q"),
            mac("Mission Control", "Mission Control", "🪟", ["ctrl"], "up"),
            mac("Spotlight", "Spotlight", "🔍", ["cmd"], "space"),
          ],
        },
      ]
    : []),
];
