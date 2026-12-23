// Light, dark, or that of the system. The setting is of the backend; the choice
// is also kept here, to apply it before the backend answers.

export type Theme = 'light' | 'dark' | 'system';

const KEY = 'theme';

/** Without a theme of its own the page follows the system. */
function show(theme: string | null): void {
  const root = document.documentElement;
  if (theme === 'light' || theme === 'dark') root.dataset.theme = theme;
  else delete root.dataset.theme;
}

/** Applies the setting at once; anything else than `light` or `dark` is `system`. */
export function applyTheme(setting: string | undefined): Theme {
  const theme = setting === 'light' || setting === 'dark' ? setting : 'system';
  show(theme);
  try {
    localStorage.setItem(KEY, theme);
  } catch {
    // Only the start is slower to take it.
  }
  return theme;
}

/** Applies the theme of the last time, if it is known. */
export function restoreTheme(): void {
  try {
    show(localStorage.getItem(KEY));
  } catch {
    // The settings will say it.
  }
}
