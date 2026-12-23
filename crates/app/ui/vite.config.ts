import { svelte } from '@sveltejs/vite-plugin-svelte';
import tailwindcss from '@tailwindcss/vite';
import { svelteTesting } from '@testing-library/svelte/vite';
import { loadEnv } from 'vite';
import { defineConfig } from 'vitest/config';

import tauri from '../tauri.conf.json' with { type: 'json' };

export default defineConfig(({ mode }) => ({
  plugins: [tailwindcss(), svelte(), svelteTesting()],
  // Tauri expects the server at this address.
  server: { port: 5173, strictPort: true },
  // The application embeds `dist`: the invented invoices must not get there.
  build: { outDir: loadEnv(mode, '.').VITE_MOCK === '1' ? 'dist-mock' : 'dist' },
  // The preview obeys the same policy as the application.
  preview: { headers: { 'Content-Security-Policy': tauri.app.security.csp } },
  test: { environment: 'jsdom', include: ['src/**/*.test.ts'] },
}));
