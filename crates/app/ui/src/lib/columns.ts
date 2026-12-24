// The widths of the columns, in pixels.

/** The filters and the list. The preview takes what is left. */
export type Columns = readonly [filters: number, list: number];

export const DEFAULT_COLUMNS: Columns = [264, 440];
export const MIN_FILTERS = 200;
export const MIN_LIST = 320;
export const MIN_PREVIEW = 280;
/** Each of the two dividers. */
export const DIVIDER = 5;

/** How much of the height of the filters is of the suppliers, in hundredths. */
export const DEFAULT_SHARE = 50;
export const MIN_SHARE = 10;
export const MAX_SHARE = 90;
/** Least height of the suppliers and of the customers. */
export const MIN_PARTY = 144;

export function parseShare(setting: string | undefined): number | undefined {
  const share = Number(setting);
  return Number.isInteger(share) && share >= MIN_SHARE && share <= MAX_SHARE ? share : undefined;
}

/** The setting: a JSON list of three widths, the last of which is of the preview. */
export function parseColumns(setting: string | undefined): Columns | undefined {
  if (!setting) return undefined;
  try {
    const [filters, list]: unknown[] = JSON.parse(setting);
    const valid = (width: unknown): width is number =>
      typeof width === 'number' && width >= 100 && width <= 10_000;
    return valid(filters) && valid(list) ? [filters, list] : undefined;
  } catch {
    return undefined;
  }
}

/** The widths that fit in a window: first the list gives way to the preview, then the filters. */
export function fitColumns([filters, list]: Columns, window: number): Columns {
  const room = window - 2 * DIVIDER - MIN_PREVIEW;
  const fittedFilters = Math.max(MIN_FILTERS, Math.min(filters, room - MIN_LIST));
  return [fittedFilters, Math.max(MIN_LIST, Math.min(list, room - fittedFilters))];
}
