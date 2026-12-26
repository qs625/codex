import type { ResolvedTheme } from "./themePreference";

export const LIGHT_TERMINAL_THEME = {
  background: "#fbfaf8",
  foreground: "#292524",
  cursor: "#0f766e",
  cursorAccent: "#fbfaf8",
  selectionBackground: "#99f6e466",
  black: "#292524",
  red: "#dc2626",
  green: "#15803d",
  yellow: "#a16207",
  blue: "#2563eb",
  magenta: "#9333ea",
  cyan: "#0f766e",
  white: "#57534e",
  brightBlack: "#78716c",
  brightRed: "#b91c1c",
  brightGreen: "#166534",
  brightYellow: "#854d0e",
  brightBlue: "#1d4ed8",
  brightMagenta: "#7e22ce",
  brightCyan: "#0e7490",
  brightWhite: "#292524",
};

export const DARK_TERMINAL_THEME = {
  background: "#15161a",
  foreground: "#d8dae0",
  cursor: "#3fb8a8",
  cursorAccent: "#15161a",
  selectionBackground: "#6fa8ff44",
  black: "#2a2c31",
  red: "#f87171",
  green: "#5cc98b",
  yellow: "#f2b35c",
  blue: "#82aaff",
  magenta: "#c792ea",
  cyan: "#3fb8a8",
  white: "#b4b7be",
  brightBlack: "#8a8e97",
  brightRed: "#fca5a5",
  brightGreen: "#86efac",
  brightYellow: "#fcd34d",
  brightBlue: "#6fa8ff",
  brightMagenta: "#d8b4fe",
  brightCyan: "#67e8f9",
  brightWhite: "#ececee",
};

export const LIGHT_INSPECTOR_OUTPUT_THEME = {
  background: "#f5f5f4",
  foreground: "#292524",
  selectionBackground: "#c7d2fe",
  selectionForeground: "#1c1917",
  selectionInactiveBackground: "#e0e7ff",
  scrollbarSliderBackground: "#78716c",
  scrollbarSliderHoverBackground: "#57534e",
  scrollbarSliderActiveBackground: "#44403c",
  black: "#292524",
  red: "#b91c1c",
  green: "#166534",
  yellow: "#854d0e",
  blue: "#1d4ed8",
  magenta: "#7e22ce",
  cyan: "#0e7490",
  white: "#57534e",
  brightBlack: "#6b635d",
  brightRed: "#991b1b",
  brightGreen: "#14532d",
  brightYellow: "#713f12",
  brightBlue: "#1e40af",
  brightMagenta: "#6b21a8",
  brightCyan: "#155e75",
  brightWhite: "#44403c",
};

export const DARK_INSPECTOR_OUTPUT_THEME = {
  background: "#15161a",
  foreground: "#d8dae0",
  selectionBackground: "#3b4a6b",
  selectionForeground: "#ececee",
  selectionInactiveBackground: "#2a2c31",
  scrollbarSliderBackground: "#3a3d44",
  scrollbarSliderHoverBackground: "#4b4f57",
  scrollbarSliderActiveBackground: "#5d626c",
  black: "#2a2c31",
  red: "#f87171",
  green: "#5cc98b",
  yellow: "#f2b35c",
  blue: "#82aaff",
  magenta: "#c792ea",
  cyan: "#3fb8a8",
  white: "#b4b7be",
  brightBlack: "#8a8e97",
  brightRed: "#fca5a5",
  brightGreen: "#86efac",
  brightYellow: "#fcd34d",
  brightBlue: "#6fa8ff",
  brightMagenta: "#d8b4fe",
  brightCyan: "#67e8f9",
  brightWhite: "#ececee",
};

export function terminalThemeFor(theme: ResolvedTheme) {
  return theme === "dark" ? DARK_TERMINAL_THEME : LIGHT_TERMINAL_THEME;
}

export function inspectorOutputThemeFor(theme: ResolvedTheme) {
  return theme === "dark"
    ? DARK_INSPECTOR_OUTPUT_THEME
    : LIGHT_INSPECTOR_OUTPUT_THEME;
}
