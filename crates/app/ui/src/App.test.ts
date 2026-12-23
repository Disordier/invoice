import { render, screen } from '@testing-library/svelte';
import { expect, test } from 'vitest';

import App from './App.svelte';

test('the window has a title and three columns', () => {
  render(App);
  expect(screen.getByRole('heading', { level: 1 }).textContent).toBe('Fatture');
  const names = screen.getAllByRole('region').map((region) => region.getAttribute('aria-label'));
  expect(names).toEqual(['Filtri', 'Elenco', 'Anteprima']);
});
