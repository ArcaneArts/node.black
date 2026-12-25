// A page outside of the editor: as a web page that needs nothing else, and on
// paper or as a PDF.

import { toHtml } from './html.ts';

const STYLE = `
:root { color-scheme: light; }
body { max-width: 660px; margin: 48px auto; padding: 0 24px; font: 16px/1.62 system-ui, sans-serif; color: #19191a; background: #fff; }
h1, h2, h3, h4 { line-height: 1.25; margin: 1.5em 0 0.4em; } h1 { font-size: 30px; margin-top: 0; } h2 { font-size: 21px; } h3 { font-size: 17px; }
a { color: inherit; text-underline-offset: 3px; } img { max-width: 100%; border-radius: 10px; }
blockquote { margin: 1em 0; padding-left: 17px; border-left: 3px solid #ddd; } hr { border: 0; border-top: 1px solid #ddd; margin: 2em 0; }
code { font: 0.88em ui-monospace, Menlo, Consolas, monospace; background: #f3f3f2; border-radius: 4px; padding: 1px 4px; } pre { background: #f6f6f5; border-radius: 10px; padding: 14px 16px; overflow-x: auto; } pre code { background: none; padding: 0; }
table { border-collapse: collapse; } th, td { text-align: left; padding: 7px 16px 7px 0; border-bottom: 1px solid #e6e6e4; vertical-align: top; }
li:has(> input) { list-style: none; margin-left: -20px; }
@media print { body { margin: 0; max-width: none; padding: 0; } pre, blockquote, table, img { break-inside: avoid; } h1, h2, h3 { break-after: avoid; } pre { white-space: pre-wrap; } }`;

export interface PaperOptions {
  title: string;
  /** The picture at this address, or null to leave only its words. */
  picture?: (address: string) => Promise<Blob | null>;
  /** Where a link leads for somebody who is not here. */
  link?: (address: string) => string;
}

const dataOf = (blob: Blob) => new Promise<string>((resolve, reject) => {
  const reader = new FileReader();
  reader.onload = () => resolve(String(reader.result));
  reader.onerror = () => reject(reader.error ?? new Error('it could not be read'));
  reader.readAsDataURL(blob);
});

/** The whole page in one file, with its pictures in it. */
export async function toPaper(text: string, { title, picture, link = (address) => address }: PaperOptions): Promise<string> {
  const page = new DOMParser().parseFromString(toHtml(text), 'text/html');
  await Promise.all([...page.querySelectorAll('img')].map(async (one) => {
    const blob = await picture?.(one.getAttribute('src') ?? '').catch(() => null);
    if (blob?.type.startsWith('image/')) one.src = await dataOf(blob);
    else one.replaceWith(one.alt);
  }));
  for (const one of page.querySelectorAll('a')) one.href = link(one.getAttribute('href') ?? '');
  const add = (tag: string, words: string) => {
    const dom = page.createElement(tag);
    dom.textContent = words;
    page.head.append(dom);
  };
  const letters = page.createElement('meta');
  letters.setAttribute('charset', 'utf-8');
  page.head.append(letters);
  add('title', title);
  add('style', STYLE);
  return `<!doctype html>\n${page.documentElement.outerHTML}\n`;
}

/** Opens the print window of the browser, which can save a PDF as well. */
export async function printPaper(paper: string, title: string): Promise<void> {
  const frame = document.createElement('iframe');
  // Out of sight, and not gone: what is not drawn is not printed.
  frame.style.cssText = 'position:fixed;right:100%;bottom:100%;width:700px;height:900px;border:0';
  frame.title = title;
  // It can be printed, and nothing in it can run.
  frame.setAttribute('sandbox', 'allow-same-origin allow-modals');
  frame.srcdoc = paper;
  const loaded = new Promise((done) => frame.addEventListener('load', done, { once: true }));
  document.body.append(frame);
  await loaded;
  const page = frame.contentWindow;
  page?.addEventListener('afterprint', () => setTimeout(() => frame.remove(), 1000));
  page?.focus();
  page?.print();
}
