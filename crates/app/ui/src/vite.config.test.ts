import { afterEach, expect, test, vi } from 'vitest';

import tauri from '../../tauri.conf.json' with { type: 'json' };
import config from '../vite.config';

afterEach(() => vi.unstubAllEnvs());

function outDir(mock: string): string | undefined {
  vi.stubEnv('VITE_MOCK', mock);
  return config({ command: 'build', mode: 'production' }).build?.outDir;
}

test('only the real interface goes where the application takes it', () => {
  expect(tauri.build.frontendDist).toBe('ui/dist');
  expect(outDir('')).toBe('dist');
  expect(outDir('1')).toBe('dist-mock');
});
