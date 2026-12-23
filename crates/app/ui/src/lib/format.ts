// How numbers and dates are written.

const counts = new Intl.NumberFormat('it-IT', { useGrouping: 'always' });

/** With the separator also in the numbers of four digits, which Italian leaves out. */
export function formatCount(count: number): string {
  return counts.format(count);
}

/** From YYYY-MM-DD to DD/MM/YYYY, without going through a time zone. */
export function formatDate(date: string | undefined): string {
  return date ? date.split('-').reverse().join('/') : 'Senza data';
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
