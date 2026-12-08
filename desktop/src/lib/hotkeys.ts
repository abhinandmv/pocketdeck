// Hotkey names shared with the Agent (pages.rs NAMED_KEYS / MODIFIERS). Keep them in step.

export const MODIFIERS = [
  ["cmd", "⌘ Cmd"],
  ["ctrl", "⌃ Ctrl"],
  ["alt", "⌥ Option/Alt"],
  ["shift", "⇧ Shift"],
] as const;

export const MEDIA_KEYS: [string, string][] = [
  ["playpause", "Play / Pause"],
  ["next", "Next track"],
  ["previous", "Previous track"],
  ["volumeup", "Volume up"],
  ["volumedown", "Volume down"],
  ["mute", "Mute"],
];

export const SPECIAL_KEYS: [string, string][] = [
  ["enter", "Return / Enter"],
  ["escape", "Escape"],
  ["tab", "Tab"],
  ["space", "Space"],
  ["backspace", "Backspace"],
  ["delete", "Delete"],
  ["up", "↑"],
  ["down", "↓"],
  ["left", "←"],
  ["right", "→"],
  ["home", "Home"],
  ["end", "End"],
  ["pageup", "Page Up"],
  ["pagedown", "Page Down"],
  ["capslock", "Caps Lock"],
  ...Array.from({ length: 20 }, (_, i): [string, string] => [`f${i + 1}`, `F${i + 1}`]),
];

const BY_CODE: Record<string, string> = {
  Enter: "enter", NumpadEnter: "enter", Escape: "escape", Tab: "tab", Space: "space",
  Backspace: "backspace", Delete: "delete", ArrowUp: "up", ArrowDown: "down", ArrowLeft: "left",
  ArrowRight: "right", Home: "home", End: "end", PageUp: "pageup", PageDown: "pagedown",
  CapsLock: "capslock", Minus: "-", Equal: "=", BracketLeft: "[", BracketRight: "]",
  Backslash: "\\", Semicolon: ";", Quote: "'", Comma: ",", Period: ".", Slash: "/", Backquote: "`",
};

/**
 * The hotkey a key press means, or null for a lone modifier (keep waiting). Uses the physical
 * key (`code`), because with ⌥ or ⇧ held `key` turns into a different character.
 */
export function fromKeyboardEvent(e: KeyboardEvent): { modifiers: string[]; key: string } | null {
  let key = BY_CODE[e.code];
  if (!key && /^Key[A-Z]$/.test(e.code)) key = e.code.slice(3).toLowerCase();
  if (!key && /^(Digit|Numpad)[0-9]$/.test(e.code)) key = e.code.slice(-1);
  if (!key && /^F([1-9]|1[0-9]|20)$/.test(e.code)) key = e.code.toLowerCase();
  if (!key) return null;
  const modifiers = [
    e.metaKey && "cmd",
    e.ctrlKey && "ctrl",
    e.altKey && "alt",
    e.shiftKey && "shift",
  ].filter(Boolean) as string[];
  return { modifiers, key };
}

/**
 * Shrinks an image (a picked file, or a data URL from the app/site icon lookup) to a 128×128 PNG,
 * cropped to the centre. An <img> rather than createImageBitmap, so .ico and .svg icons work too.
 */
export async function toIcon(source: File | string): Promise<string> {
  const src = typeof source === "string" ? source : URL.createObjectURL(source);
  const img = new Image();
  img.src = src;
  try {
    await img.decode();
  } finally {
    if (typeof source !== "string") URL.revokeObjectURL(src);
  }
  const w = img.naturalWidth || 128;
  const h = img.naturalHeight || 128;
  const side = Math.min(w, h);
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = 128;
  canvas.getContext("2d")!.drawImage(img, (w - side) / 2, (h - side) / 2, side, side, 0, 0, 128, 128);
  const url = canvas.toDataURL("image/png");
  // Must stay under the Agent's limit (pages.rs MAX_IMAGE_CHARS).
  if (url.length > 90_000) throw new Error("That image is too detailed for a Key. Try a simpler one.");
  return url;
}
