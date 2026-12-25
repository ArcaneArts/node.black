// Opens a PDF with pdf.js, which is Mozilla's and also in Firefox. It is only
// loaded for this, and nothing in a PDF is ever run.

import { getDocument, GlobalWorkerOptions, type PDFDocumentLoadingTask } from 'pdfjs-dist';
import worker from 'pdfjs-dist/build/pdf.worker.min.mjs?url';

GlobalWorkerOptions.workerSrc = worker;

/** Letters of Chinese, Japanese and Korean, and pictures as scanners pack them.
 * pdf.js asks for one by its name when a file needs it. */
const PARTS = new Map(Object.entries({
  ...import.meta.glob<string>('../node_modules/pdfjs-dist/cmaps/*.bcmap', { query: '?url&no-inline', import: 'default', eager: true }),
  ...import.meta.glob<string>('../node_modules/pdfjs-dist/wasm/{jbig2,openjpeg,qcms_bg}.wasm', { query: '?url&no-inline', import: 'default', eager: true }),
}).map(([path, address]) => [path.slice(path.lastIndexOf('/') + 1), address]));

class Parts {
  async fetch({ filename }: { filename: string }): Promise<Uint8Array> {
    const address = PARTS.get(filename);
    const got = address && (await fetch(address));
    if (!got || !got.ok) throw new Error(`there is no ${filename}`);
    return new Uint8Array(await got.arrayBuffer());
  }
}

export const openPdf = (url: string): PDFDocumentLoadingTask => getDocument({
  url, BinaryDataFactory: Parts, useWorkerFetch: false, useSystemFonts: true, enableXfa: false,
  // Without these it does not even ask for them.
  cMapUrl: '/', wasmUrl: '/',
  // Only what is looked at is loaded, if the server can send parts.
  disableAutoFetch: true, disableStream: true,
  // More makes the browser of a phone give up.
  maxImageSize: 64_000_000, canvasMaxAreaInBytes: 64_000_000,
});
