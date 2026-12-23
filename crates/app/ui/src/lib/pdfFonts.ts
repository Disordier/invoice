// The fonts that a PDF can use without holding them. They are part of the application, so that a
// page is drawn the same on every system, and they arrive as code: the policy of the application
// lets the interface load its scripts, not fetch its own files.

type Load = () => Promise<string>;

/** Those of pdf.js, without the sans serif, whose files are under the GPL. */
const FOXIT = import.meta.glob<string>('../../node_modules/pdfjs-dist/standard_fonts/Foxit*.pfb', {
  query: '?url&inline',
  import: 'default',
});

/** Arimo (SIL Open Font License) has the measures of the sans serif that pdf.js asks for. */
const SANS: Record<string, Load> = {
  'LiberationSans-Regular.ttf': async () =>
    (await import('@expo-google-fonts/arimo/400Regular/Arimo_400Regular.ttf?url&inline')).default,
  'LiberationSans-Italic.ttf': async () =>
    (await import('@expo-google-fonts/arimo/400Regular_Italic/Arimo_400Regular_Italic.ttf?url&inline')).default,
  'LiberationSans-Bold.ttf': async () =>
    (await import('@expo-google-fonts/arimo/700Bold/Arimo_700Bold.ttf?url&inline')).default,
  'LiberationSans-BoldItalic.ttf': async () =>
    (await import('@expo-google-fonts/arimo/700Bold_Italic/Arimo_700Bold_Italic.ttf?url&inline')).default,
};

const FONTS = new Map<string, Load>([
  ...Object.entries(FOXIT).map(([path, load]): [string, Load] => [path.slice(path.lastIndexOf('/') + 1), load]),
  ...Object.entries(SANS),
]);

/** Takes the place of the one of pdf.js, which would fetch the files. */
export class LocalFonts {
  async fetch({ kind, filename }: { kind: string; filename: string }): Promise<Uint8Array> {
    const load = kind === 'standardFontDataUrl' ? FONTS.get(filename) : undefined;
    if (!load) throw new Error(`no data for ${kind}`);
    const url = await load();
    return Uint8Array.from(atob(url.slice(url.indexOf(',') + 1)), (c) => c.charCodeAt(0));
  }
}
