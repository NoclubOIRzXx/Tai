// Windows virtual-key codes → a full-size ANSI keyboard. Left/right modifiers
// arrive as distinct VKs from Raw Input, so a physical key lights up on its own.
export interface InputKeyDef {
  label: string;
  vk: number;
  /** Width in key units (1u is a letter key). */
  w?: number;
  /** Blank space before the key, in key units. */
  before?: number;
  /** Longer name for tooltips when the short keycap label would be ambiguous. */
  name?: string;
  /** One-based position and height in the numeric keypad's 4 × 5 grid. */
  row?: number;
  col?: number;
  h?: number;
}

export const INPUT_KEY_ROWS: InputKeyDef[][] = [
  [
    { label: "Esc", vk: 0x1b },
    { label: "F1", vk: 0x70, before: 1 },
    { label: "F2", vk: 0x71 },
    { label: "F3", vk: 0x72 },
    { label: "F4", vk: 0x73 },
    { label: "F5", vk: 0x74, before: 0.5 },
    { label: "F6", vk: 0x75 },
    { label: "F7", vk: 0x76 },
    { label: "F8", vk: 0x77 },
    { label: "F9", vk: 0x78, before: 0.5 },
    { label: "F10", vk: 0x79 },
    { label: "F11", vk: 0x7a },
    { label: "F12", vk: 0x7b },
  ],
  [
    { label: "`", vk: 0xc0 },
    ...[0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x30].map((vk) => ({ label: String.fromCharCode(vk), vk })),
    { label: "-", vk: 0xbd },
    { label: "=", vk: 0xbb },
    { label: "Backspace", vk: 0x08, w: 2 },
  ],
  [
    { label: "Tab", vk: 0x09, w: 1.5 },
    ..."QWERTYUIOP".split("").map((label) => ({ label, vk: label.charCodeAt(0) })),
    { label: "[", vk: 0xdb },
    { label: "]", vk: 0xdd },
    { label: "\\", vk: 0xdc, w: 1.5 },
  ],
  [
    { label: "Caps", vk: 0x14, w: 1.75 },
    ..."ASDFGHJKL".split("").map((label) => ({ label, vk: label.charCodeAt(0) })),
    { label: ";", vk: 0xba },
    { label: "'", vk: 0xde },
    { label: "Enter", vk: 0x0d, w: 2.25 },
  ],
  [
    { label: "Shift", vk: 0xa0, w: 2.25 },
    ..."ZXCVBNM".split("").map((label) => ({ label, vk: label.charCodeAt(0) })),
    { label: ",", vk: 0xbc },
    { label: ".", vk: 0xbe },
    { label: "/", vk: 0xbf },
    { label: "Shift", vk: 0xa1, w: 2.75 },
  ],
  [
    { label: "Ctrl", vk: 0xa2, w: 1.25 },
    { label: "Win", vk: 0x5b, w: 1.25 },
    { label: "Alt", vk: 0xa4, w: 1.25 },
    { label: "Space", vk: 0x20, w: 6.25 },
    { label: "Alt", vk: 0xa5, w: 1.25 },
    { label: "Win", vk: 0x5c, w: 1.25 },
    { label: "Menu", vk: 0x5d, w: 1.25 },
    { label: "Ctrl", vk: 0xa3, w: 1.25 },
  ],
];

export const INPUT_NAV_ROWS: InputKeyDef[][] = [
  [
    { label: "PrtSc", vk: 0x2c },
    { label: "ScrLk", vk: 0x91 },
    { label: "Pause", vk: 0x13 },
  ],
  [
    { label: "Ins", vk: 0x2d },
    { label: "Home", vk: 0x24 },
    { label: "PgUp", vk: 0x21 },
  ],
  [
    { label: "Del", vk: 0x2e },
    { label: "End", vk: 0x23 },
    { label: "PgDn", vk: 0x22 },
  ],
];

export const INPUT_ARROW_ROWS: InputKeyDef[][] = [
  [{ label: "↑", vk: 0x26 }],
  [
    { label: "←", vk: 0x25 },
    { label: "↓", vk: 0x28 },
    { label: "→", vk: 0x27 },
  ],
];

/** Raw Input marks the extended Enter as E0. The tracker gives it its own slot. */
export const VK_NUMPAD_ENTER = 0x100;

/** The numeric keypad sits to the right of the navigation and arrow clusters. */
export const INPUT_NUMPAD_KEYS: InputKeyDef[] = [
  { label: "NumLk", name: "NumLock", vk: 0x90, row: 1, col: 1 },
  { label: "/", name: "Num /", vk: 0x6f, row: 1, col: 2 },
  { label: "*", name: "Num *", vk: 0x6a, row: 1, col: 3 },
  { label: "-", name: "Num -", vk: 0x6d, row: 1, col: 4 },
  { label: "7", name: "Num 7", vk: 0x67, row: 2, col: 1 },
  { label: "8", name: "Num 8", vk: 0x68, row: 2, col: 2 },
  { label: "9", name: "Num 9", vk: 0x69, row: 2, col: 3 },
  { label: "+", name: "Num +", vk: 0x6b, row: 2, col: 4, h: 2 },
  { label: "4", name: "Num 4", vk: 0x64, row: 3, col: 1 },
  { label: "5", name: "Num 5", vk: 0x65, row: 3, col: 2 },
  { label: "6", name: "Num 6", vk: 0x66, row: 3, col: 3 },
  { label: "1", name: "Num 1", vk: 0x61, row: 4, col: 1 },
  { label: "2", name: "Num 2", vk: 0x62, row: 4, col: 2 },
  { label: "3", name: "Num 3", vk: 0x63, row: 4, col: 3 },
  { label: "Enter", name: "Num Enter", vk: VK_NUMPAD_ENTER, row: 4, col: 4, h: 2 },
  { label: "0", name: "Num 0", vk: 0x60, row: 5, col: 1, w: 2 },
  { label: ".", name: "Num .", vk: 0x6e, row: 5, col: 3 },
];

/** VKs drawn on the full board. Everything else is still in totals and "other keys". */
export const INPUT_BOARD_VKS = new Set(
  [...INPUT_KEY_ROWS, ...INPUT_NAV_ROWS, ...INPUT_ARROW_ROWS, INPUT_NUMPAD_KEYS].flat().map((k) => k.vk),
);

/** Human-readable names for VKs outside the board (numeric row already uses its symbols). */
export function inputKeyName(vk: number): string {
  const known: Record<number, string> = {
    0x5d: "Menu",
    0x90: "NumLock",
    0x6a: "Num *",
    0x6b: "Num +",
    0x6d: "Num -",
    0x6e: "Num .",
    0x6f: "Num /",
    [VK_NUMPAD_ENTER]: "Num Enter",
    0xba: ";",
    0xbb: "=",
    0xbc: ",",
    0xbd: "-",
    0xbe: ".",
    0xbf: "/",
    0xc0: "`",
    0xdb: "[",
    0xdc: "\\",
    0xdd: "]",
    0xde: "'",
  };
  if (known[vk]) return known[vk];
  if (vk >= 0x60 && vk <= 0x69) return `Num ${vk - 0x60}`;
  if (vk >= 0x30 && vk <= 0x39) return String.fromCharCode(vk);
  if (vk >= 0x41 && vk <= 0x5a) return String.fromCharCode(vk);
  return `VK 0x${vk.toString(16).toUpperCase().padStart(2, "0")}`;
}
