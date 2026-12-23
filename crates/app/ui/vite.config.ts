/// <reference types="node" />
import { svelte } from '@sveltejs/vite-plugin-svelte';
import tailwindcss from '@tailwindcss/vite';
import { svelteTesting } from '@testing-library/svelte/vite';
import { readFileSync } from 'node:fs';
import { loadEnv, type Plugin } from 'vite';
import { defineConfig } from 'vitest/config';

import tauri from '../tauri.conf.json' with { type: 'json' };

/**
 * The decoders of pdf.js in plain JavaScript, with their licences: the policy of the application
 * does not allow those in WebAssembly. They are asked by name, so they keep it.
 */
function pdfDecoders(): Plugin {
  const files = [
    'jbig2_nowasm_fallback.js',
    'openjpeg_nowasm_fallback.js',
    'LICENSE_JBIG2',
    'LICENSE_OPENJPEG',
    'LICENSE_PDFJS_JBIG2',
    'LICENSE_PDFJS_OPENJPEG',
  ];
  return {
    name: 'pdf-decoders',
    apply: 'build',
    generateBundle() {
      for (const name of files) {
        const source = readFileSync(new URL(`./node_modules/pdfjs-dist/wasm/${name}`, import.meta.url));
        this.emitFile({ type: 'asset', fileName: `pdfjs/${name}`, source });
      }
    },
  };
}

export default defineConfig(({ mode }) => ({
  plugins: [tailwindcss(), svelte(), svelteTesting(), pdfDecoders()],
  // Tauri expects the server at this address.
  server: { port: 5173, strictPort: true },
  // The application embeds `dist`: the invented invoices must not get there.
  build: { outDir: loadEnv(mode, '.').VITE_MOCK === '1' ? 'dist-mock' : 'dist' },
  // The preview obeys the same policy as the application.
  preview: { headers: { 'Content-Security-Policy': tauri.app.security.csp } },
  test: { environment: 'jsdom', include: ['src/**/*.test.ts'] },
}));
