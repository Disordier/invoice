// @vitest-environment node
/// <reference types="node" />
import tailwindcss from '@tailwindcss/vite';
import { readFileSync } from 'node:fs';
import { build, type Rolldown } from 'vite';
import { beforeAll, expect, test } from 'vitest';

let css = '';

beforeAll(async () => {
  const result = await build({
    configFile: false,
    logLevel: 'silent',
    plugins: [tailwindcss()],
    build: { write: false, rolldownOptions: { input: 'src/app.css' } },
  });
  const { output } = result as Rolldown.RolldownOutput;
  css = output.flatMap((file) => (file.type === 'asset' && file.fileName.endsWith('.css') ? [String(file.source)] : [])).join('');
}, 30_000);

/** The variables of each rule that sets the colours of a theme. */
function themes() {
  return [...css.matchAll(/([^{}]+)\{([^{}]*--color-primary:[^{}]*)\}/g)].map(([, selector, body]) => ({
    selector: selector!.trim(),
    values: new Map([...body!.matchAll(/([\w-]+):([^;]+)/g)].map(([, name, value]) => [name!, value!.trim()])),
  }));
}

test('however a theme is chosen, its colours are those of the app', () => {
  const all = themes();
  const accents = (part: string) => all.filter(({ selector }) => selector.includes(part)).map(({ values }) => values.get('--color-primary'));
  // Two rules for the same theme would leave the choice to their specificity.
  expect(accents('[data-theme=light]')).toEqual(['#0e7490']);
  expect(accents('[data-theme=dark]')).toEqual(['#5cc8e6']);
  // That of the system.
  expect(accents(':where(:root)')).toEqual(['#0e7490']);
  expect(accents(':root:not([data-theme])')).toEqual(['#5cc8e6']);
  expect(new Set(all.map(({ values }) => values.get('--color-primary')))).toEqual(new Set(['#0e7490', '#5cc8e6']));
});

test('what the app does not say of a theme is there all the same', () => {
  for (const name of ['light', 'dark']) {
    const own = readFileSync(`node_modules/daisyui/theme/${name}.css`, 'utf8');
    const wanted = [...own.matchAll(/^([\w-]+):/gm)].map(([, variable]) => variable!);
    expect(wanted.length).toBeGreaterThan(25);
    for (const { selector, values } of themes().filter(({ values }) => values.get('color-scheme') === name)) {
      expect([...values.keys()], selector).toEqual(expect.arrayContaining(wanted));
    }
  }
});
