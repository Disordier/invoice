import { render, screen } from '@testing-library/svelte';
import { expect, test, vi } from 'vitest';

import App from './App.svelte';

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/api/core', () => ({ invoke }));

test('the window has a title and three columns', async () => {
  invoke.mockResolvedValue({ version: '9.8.7', logPath: '', dataPath: '' });
  render(App);
  expect(screen.getByRole('heading', { level: 1 }).textContent).toBe('Fatture');
  const names = screen.getAllByRole('region').map((region) => region.getAttribute('aria-label'));
  expect(names).toEqual(['Filtri', 'Elenco', 'Anteprima']);
  expect(await screen.findByText('9.8.7')).toBeTruthy();
});
