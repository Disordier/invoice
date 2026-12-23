import { afterEach, expect, test, vi } from 'vitest';

import { applyTheme, restoreTheme } from './theme';

const applied = () => document.documentElement.dataset.theme;

afterEach(() => {
  vi.restoreAllMocks();
  document.documentElement.removeAttribute('data-theme');
  localStorage.clear();
});

test('the theme of the last time is there before the settings are', () => {
  applyTheme('dark');
  document.documentElement.removeAttribute('data-theme');
  restoreTheme();
  expect(applied()).toBe('dark');

  applyTheme('system');
  restoreTheme();
  expect(applied()).toBeUndefined();
});

test('without a place to remember it the theme applies all the same', () => {
  vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
    throw new Error('full');
  });
  vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => {
    throw new Error('denied');
  });
  applyTheme('light');
  expect(applied()).toBe('light');
  restoreTheme();
  expect(applied()).toBe('light');
});
