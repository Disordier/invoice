// How numbers and dates are written.

const counts = new Intl.NumberFormat('it-IT', { useGrouping: 'always' });

/** With the separator also in the numbers of four digits, which Italian leaves out. */
export function formatCount(count: number): string {
  return counts.format(count);
}

const sizes = new Intl.NumberFormat('it-IT', { maximumFractionDigits: 1 });

export function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} byte`;
  const [value, unit] = bytes < 1024 ** 2 ? [bytes / 1024, 'KB'] : [bytes / 1024 ** 2, 'MB'];
  return `${sizes.format(value)} ${unit}`;
}

/** From YYYY-MM-DD to DD/MM/YYYY, without going through a time zone. */
export function formatDate(date: string | undefined): string {
  return date ? date.split('-').reverse().join('/') : 'Senza data';
}

/** From YYYY-MM-DDTHH:MM:SSZ to DD/MM/YYYY HH:MM:SS UTC. */
export function formatTime(time: string): string {
  return `${formatDate(time.slice(0, 10))} ${time.slice(11, 19)} UTC`;
}

export const MONTHS = [
  'Gennaio',
  'Febbraio',
  'Marzo',
  'Aprile',
  'Maggio',
  'Giugno',
  'Luglio',
  'Agosto',
  'Settembre',
  'Ottobre',
  'Novembre',
  'Dicembre',
];
