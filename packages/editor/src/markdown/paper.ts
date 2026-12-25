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
  /** What a node that is shown in the page looks like on paper, as HTML. It is
   * cleaned here. Null leaves its name as a link. */
  embed?: (address: string, words: string) => Promise<string | null>;
  /** Where a link leads for somebody who is not here. */
  link?: (address: string) => string;
}

const dataOf = (blob: Blob) => new Promise<string>((resolve, reject) => {
  const reader = new FileReader();
  reader.onload = () => resolve(String(reader.result));
  reader.onerror = () => reject(reader.error ?? new Error('it could not be read'));
  reader.readAsDataURL(blob);
});

const TAGS = new Set('a b blockquote br caption code div em figcaption figure h1 h2 h3 h4 h5 h6 hr i img input li ol p pre s small span strong sub sup table tbody td tfoot th thead time tr u ul'.split(' '));
const KEPT = new Set(['alt', 'colspan', 'rowspan', 'align', 'checked', 'title', 'start']);
/** Looks that cannot load or cover anything. */
const LOOKS = new Set(['background-color', 'color', 'text-align', 'font-weight', 'font-style', 'text-decoration', 'white-space', 'width', 'padding', 'padding-left', 'border-radius']);

/** HTML from the program around the editor, with nothing in it that runs, loads or
 * leads to a place that a browser would act on. */
function cleaned(html: string, page: Document): DocumentFragment {
  const out = page.createDocumentFragment();
  const copy = (from: Node, to: Node): void => {
    for (const one of from.childNodes) {
      if (one.nodeType === 3) { to.appendChild(page.createTextNode(one.nodeValue ?? '')); continue; }
      if (!(one.nodeType === 1)) continue;
      const element = one as HTMLElement;
      const tag = element.tagName.toLowerCase();
      if (/^(?:script|style|template|iframe|object|embed|noscript|svg|math|title|head)$/.test(tag)) continue;
      // What a tag of no use holds is still words.
      if (!TAGS.has(tag)) { copy(element, to); continue; }
      const made = page.createElement(tag);
      for (const { name, value } of element.attributes) if (KEPT.has(name)) made.setAttribute(name, value);
      const [href, src] = [element.getAttribute('href') ?? '', element.getAttribute('src') ?? ''];
      if (tag === 'a' && /^(?:https?:|mailto:|node:)/i.test(href)) made.setAttribute('href', href);
      if (tag === 'img') { if (!/^data:image\/(?:png|jpeg|gif|webp);base64,/i.test(src)) continue; made.setAttribute('src', src); }
      if (tag === 'input') { if (element.getAttribute('type') !== 'checkbox') continue; made.setAttribute('type', 'checkbox'); made.setAttribute('disabled', ''); }
      const looks = [...element.style].map((name) => [name, element.style.getPropertyValue(name)] as const)
        .filter(([name, value]) => LOOKS.has(name) && !/url|expression|var\(|^(?:initial|transparent)$/i.test(value)).map((one) => one.join(':')).join(';');
      if (looks) made.setAttribute('style', looks);
      copy(element, made);
      to.appendChild(made);
    }
  };
  copy(new DOMParser().parseFromString(html, 'text/html').body, out);
  return out;
}

/** The whole page in one file, with its pictures in it. */
export async function toPaper(text: string, { title, picture, embed, link = (address) => address }: PaperOptions): Promise<string> {
  const page = new DOMParser().parseFromString(toHtml(text), 'text/html');
  await Promise.all([...page.querySelectorAll('img')].map(async (one) => {
    const address = one.getAttribute('src') ?? '';
    const isNode = address.startsWith('node:');
    const blob = await picture?.(address).catch(() => null);
    if (blob?.type.startsWith('image/')) return void (one.src = await dataOf(blob));
    const html = isNode ? await embed?.(address, one.alt).catch(() => null) : null;
    const parts = html ? cleaned(html, page) : null;
    if (parts?.hasChildNodes()) {
      const alone = one.parentElement?.tagName === 'P' && one.parentElement.childNodes.length === 1;
      return (alone ? one.parentElement : one)?.replaceWith(parts);
    }
    if (!isNode) return one.replaceWith(one.alt);
    // `link` says below where it leads.
    const to = page.createElement('a');
    to.setAttribute('href', address);
    to.textContent = one.alt || 'Something that is not here';
    one.replaceWith(to);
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
