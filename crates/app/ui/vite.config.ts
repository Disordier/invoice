/// <reference types="node" />
import { svelte } from '@sveltejs/vite-plugin-svelte';
import tailwindcss from '@tailwindcss/vite';
import { svelteTesting } from '@testing-library/svelte/vite';
import { readFileSync } from 'node:fs';
import { loadEnv, type Plugin } from 'vite';
import { defineConfig } from 'vitest/config';

import tauri from '../tauri.conf.json' with { type: 'json' };

/**
 * What the build takes as it is for pdf.js: its decoders in plain JavaScript, as the policy of the
 * application does not allow those in WebAssembly, and the licences of them and of the fonts of
 * `pdfFonts.ts`. The decoders are asked by name, so they keep it.
 */
function pdfFiles(): Plugin {
  const wasm = (name: string) => [`pdfjs/${name}`, `pdfjs-dist/wasm/${name}`] as const;
  const files = [
    wasm('jbig2_nowasm_fallback.js'),
    wasm('openjpeg_nowasm_fallback.js'),
    wasm('LICENSE_JBIG2'),
    wasm('LICENSE_OPENJPEG'),
    wasm('LICENSE_PDFJS_JBIG2'),
    wasm('LICENSE_PDFJS_OPENJPEG'),
    ['licenses/LICENSE_FOXIT', 'pdfjs-dist/standard_fonts/LICENSE_FOXIT'],
    ['licenses/LICENSE_ARIMO', '@expo-google-fonts/arimo/LICENSE_FONT'],
  ] as const;
  return {
    name: 'pdf-files',
    apply: 'build',
    generateBundle() {
      for (const [fileName, path] of files) {
        const source = readFileSync(new URL(`./node_modules/${path}`, import.meta.url));
        this.emitFile({ type: 'asset', fileName, source });
      }
    },
  };
}

export default defineConfig(({ mode }) => ({
  plugins: [tailwindcss(), svelte(), svelteTesting(), pdfFiles()],
  // Tauri expects the server at this address.
  // The notices, at the root of the repository, are the only file outside this folder.
  server: { port: 5173, strictPort: true, fs: { allow: ['.', '../../../THIRD-PARTY-NOTICES.md'] } },
  // The application embeds `dist`: the invented invoices must not get there.
  build: { outDir: loadEnv(mode, '.').VITE_MOCK === '1' ? 'dist-mock' : 'dist' },
  // The preview obeys the same policy as the application.
  preview: { headers: { 'Content-Security-Policy': tauri.app.security.csp } },
  test: { environment: 'jsdom', include: ['src/**/*.test.ts'] },
}));
