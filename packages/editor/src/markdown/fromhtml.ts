// Web pages, mail and Word as clean Markdown. Keeps what a page can hold, such
// as headings, lists, tables and links, and drops the rest.

import { written } from './grid.ts';
import { type Atom, compose, linkTo, literalAtoms, type Wrap, wrapFor } from './inline.ts';
import { guarded } from './settle.ts';

const BLOCKS = new Set('ADDRESS ARTICLE ASIDE BLOCKQUOTE BODY CENTER DD DETAILS DIV DL DT FIGCAPTION FIGURE FOOTER FORM H1 H2 H3 H4 H5 H6 HEADER HR LI MAIN NAV OL P PRE SECTION SUMMARY TABLE TBODY TD TFOOT TH THEAD TR UL'.split(' '));
const SKIPPED = new Set('SCRIPT STYLE META LINK TITLE HEAD NOSCRIPT TEMPLATE OBJECT IFRAME SVG BUTTON SELECT TEXTAREA AUDIO VIDEO CANVAS'.split(' '));

const known = () => true;

const styleOf = (dom: Element, name: string) => new RegExp(`(?:^|;)\\s*${name}\\s*:\\s*([^;]+)`, 'i').exec(dom.getAttribute('style') ?? '')?.[1]?.trim().toLowerCase() ?? '';
const isBlock = (node: Node): node is HTMLElement => node instanceof HTMLElement && BLOCKS.has(node.tagName);
const hasBlocks = (dom: Element) => [...dom.querySelectorAll('*')].some((one) => BLOCKS.has(one.tagName));

interface Item {
  level: number;
  ordered: boolean;
  text: string;
}

export function fromHtml(html: string): string {
  const { body } = new DOMParser().parseFromString(html, 'text/html');
  return blocks(body).join('\n\n');
}

/** The looks an element gives to the words in it. */
function looks(dom: Element, wraps: readonly Wrap[]): readonly Wrap[] {
  let out = wraps;
  const add = (wrap: Wrap) => {
    if (!out.some((one) => one.format === wrap.format)) out = [...out, wrap];
  };
  const drop = (format: Wrap['format']) => {
    out = out.filter((one) => one.format !== format);
  };
  const { tagName } = dom;
  const weight = styleOf(dom, 'font-weight');
  const slant = styleOf(dom, 'font-style');
  const line = `${styleOf(dom, 'text-decoration')} ${styleOf(dom, 'text-decoration-line')}`;
  if (tagName === 'A') {
    const address = (dom.getAttribute('href') ?? '').trim();
    if (address && !/^(?:javascript|vbscript|data|file|about):/i.test(address) && !address.startsWith('#')) {
      const same = dom.textContent?.trim() === address && /^[a-z][\w+.-]+:\S+$/i.test(address);
      add(same ? { format: 'link', open: '<', close: '>', from: -1, to: -1 } : linkTo(address));
    }
  }
  if (tagName === 'B' || tagName === 'STRONG') add(wrapFor('strong'));
  if (tagName === 'I' || tagName === 'EM' || tagName === 'CITE') add(wrapFor('em'));
  if (tagName === 'S' || tagName === 'DEL' || tagName === 'STRIKE' || line.includes('line-through')) add(wrapFor('strike'));
  // Google Docs puts everything into a <b> that is not bold.
  if (/^(?:bold|bolder|[6-9]00)$/.test(weight)) add(wrapFor('strong'));
  else if (/^(?:normal|[1-5]00)$/.test(weight)) drop('strong');
  if (slant === 'italic') add(wrapFor('em'));
  else if (slant === 'normal') drop('em');
  if (tagName === 'CODE' || tagName === 'TT' || tagName === 'SAMP' || tagName === 'KBD') out = [...out.filter((one) => one.format === 'link'), wrapFor('code')];
  if (tagName === 'SUB' || tagName === 'SUP') add({ format: 'html', open: `<${tagName.toLowerCase()}>`, close: `</${tagName.toLowerCase()}>`, from: -1, to: -1 });
  return out;
}

const hidden = (dom: Element) => SKIPPED.has(dom.tagName.toUpperCase()) || styleOf(dom, 'display') === 'none' || /ignore/.test(styleOf(dom, 'mso-list'));

function collect(node: Node, wraps: readonly Wrap[], out: Atom[]): void {
  if (node instanceof Text) {
    out.push(...literalAtoms(node.data.replace(/[\t\n\r ]+/g, ' ').replace(/\u200b|\ufeff/g, ''), wraps));
    return;
  }
  if (!(node instanceof Element) || hidden(node)) return;
  if (node.tagName === 'BR') {
    out.push({ kind: 'hard', src: '\\\n', show: '\n', wraps, at: -1 });
    return;
  }
  if (node instanceof HTMLImageElement) {
    const address = node.getAttribute('src') ?? '';
    if (!address || /^(?:data|blob|file|cid):/i.test(address)) return;
    const words = (node.getAttribute('alt') ?? '').replace(/[[\]\n]/g, ' ').trim();
    out.push({ kind: 'object', src: `!${linkTo(address).open}${words}${linkTo(address).close}`, show: '\uFFFC', wraps, at: -1 });
    return;
  }
  const inner = looks(node, wraps);
  for (const child of node.childNodes) collect(child, inner, out);
}

/** Words as Markdown, one space where there were several. */
function inline(nodes: readonly Node[], oneLine = false): string {
  const all: Atom[] = [];
  for (const node of nodes) collect(node, [], all);
  const space = (atom: Atom | undefined) => atom === undefined || atom.kind === 'hard' || (atom.show === ' ' && !atom.wraps.some((wrap) => wrap.format === 'code'));
  let atoms = all.filter((atom, i) => atom.show !== ' ' || atom.kind !== 'char' || !space(all[i - 1]));
  if (oneLine) atoms = atoms.map((atom) => (atom.kind === 'hard' ? { ...atom, src: '<br>' } : atom));
  while (atoms.length > 0 && space(atoms[0])) atoms = atoms.slice(1);
  while (atoms.length > 0 && space(atoms.at(-1))) atoms = atoms.slice(0, -1);
  const { text } = compose(atoms, known).written;
  return text;
}

function blocks(parent: Element): string[] {
  const out: string[] = [];
  let line: Node[] = [];
  let word: Item[] = [];
  const flushLine = () => {
    // Two <br> after each other are how many programs write a new paragraph.
    const text = inline(line);
    line = [];
    for (const part of text.split(/(?:\\\n){2,}/)) if (part.trim()) out.push(guarded(part));
  };
  const flushWord = () => {
    if (word.length > 0) out.push(listOf(word));
    word = [];
  };
  for (const child of parent.childNodes) {
    if (child instanceof Element && hidden(child)) continue;
    const inlineBlock = child instanceof Element && !isBlock(child) && hasBlocks(child);
    if (!isBlock(child) && !inlineBlock) {
      line.push(child);
      continue;
    }
    if (!(child instanceof Element)) continue;
    flushLine();
    const mso = /l(\d+)\s+level(\d+)/.exec(styleOf(child, 'mso-list'));
    if (mso) {
      const mark = [...child.querySelectorAll('*')].find((one) => /ignore/.test(styleOf(one, 'mso-list')))?.textContent?.trim() ?? '';
      word.push({ level: Number(mso[2]) - 1, ordered: /^\(?[a-z0-9]+[.)]/i.test(mark), text: inline([...child.childNodes]) });
      continue;
    }
    flushWord();
    out.push(...(inlineBlock ? blocks(child) : block(child)));
  }
  flushLine();
  flushWord();
  return out;
}

/** Word writes lists as paragraphs that know how deep they are. */
function listOf(items: readonly Item[]): string {
  const counts: number[] = [];
  const widths: number[] = [];
  return items.map(({ level, ordered, text }) => {
    counts.length = Math.min(counts.length, level + 1);
    counts[level] = (counts[level] ?? 0) + 1;
    const mark = ordered ? `${counts[level]}. ` : '- ';
    widths[level] = mark.length;
    const lead = ' '.repeat(widths.slice(0, level).reduce((sum, width) => sum + (width || 2), 0));
    return `${lead}${mark}${text.replace(/\n/g, `\n${lead}${' '.repeat(mark.length)}`)}`;
  }).join('\n');
}

const indented = (text: string, by: number) => text.replace(/\n(?!\n|$)/g, `\n${' '.repeat(by)}`);

function block(dom: Element): string[] {
  const { tagName } = dom;
  const heading = /^H([1-6])$/.exec(tagName)?.[1];
  if (heading) {
    const words = inline([...dom.childNodes]).replace(/\\?\n/g, ' ');
    // A heading is bold already.
    const plain = /^\*\*([^*]+)\*\*$/.exec(words)?.[1] ?? words;
    return plain ? [`${'#'.repeat(Number(heading))} ${plain}`] : [];
  }
  if (tagName === 'HR') return ['---'];
  if (tagName === 'BLOCKQUOTE') return quoted(blocks(dom));
  if (tagName === 'PRE') return [code(dom)];
  if (tagName === 'TABLE') return table(dom);
  if (tagName === 'UL' || tagName === 'OL') return [list(dom)].filter(Boolean);
  if (tagName === 'LI') return [list(dom.parentElement ?? dom)];
  return blocks(dom);
}

const quoted = (inner: string[]) => (inner.length > 0 ? [inner.join('\n\n').split('\n').map((line) => (line ? `> ${line}` : '>')).join('\n')] : []);

function code(dom: Element): string {
  const inner = dom.querySelector('code') ?? dom;
  const copy = dom.cloneNode(true);
  if (copy instanceof Element) for (const br of copy.querySelectorAll('br')) br.replaceWith('\n');
  const text = (copy.textContent ?? '').replace(/\r\n?/g, '\n').replace(/^\n|\n+$/g, '');
  const language = /(?:language|lang|highlight-source)-([\w+#-]+)/.exec(`${inner.className} ${dom.className} ${dom.parentElement?.className ?? ''}`)?.[1] ?? '';
  const fence = '`'.repeat(Math.max(3, ...[...text.matchAll(/^\s*(`{3,})/gm)].map((run) => (run[1]?.length ?? 0) + 1)));
  return `${fence}${language}\n${text}\n${fence}`;
}

function list(dom: Element): string {
  const ordered = dom.tagName === 'OL';
  let number = Number(dom.getAttribute('start') ?? 1) || 1;
  const out: string[] = [];
  let loose = false;
  for (const child of dom.children) {
    if (hidden(child)) continue;
    if (child.tagName === 'UL' || child.tagName === 'OL') {
      // A list right inside a list belongs to the item before it.
      const inner = list(child);
      const width = ordered ? 3 : 2;
      out.push(`${' '.repeat(width)}${indented(inner, width)}`);
      continue;
    }
    const box = child.querySelector('input[type=checkbox]');
    const own = box && box.closest('li') === child ? box : null;
    const state = own ? (own.hasAttribute('checked') ? '[x] ' : '[ ] ') : '';
    const mark = ordered ? `${number++}. ` : '- ';
    const parts = blocks(child);
    const lists = parts.map((part) => /^(?:[-+*]|\d+[.)]) /.test(part));
    loose ||= parts.some((_, i) => i > 0 && !lists[i]);
    let text = parts[0] ?? '';
    parts.slice(1).forEach((part, i) => {
      text += `${lists[i + 1] ? '\n' : '\n\n'}${part}`;
    });
    out.push(`${mark}${state}${indented(text, mark.length)}`.trimEnd());
  }
  return out.join(loose ? '\n\n' : '\n');
}

function table(dom: Element): string[] {
  const rows = [...dom.querySelectorAll('tr')].filter((row) => row.closest('table') === dom && !hidden(row));
  const cells = rows.map((row) => [...row.children].filter((cell) => cell.tagName === 'TD' || cell.tagName === 'TH'));
  const columns = Math.max(0, ...cells.map((row) => row.length));
  // Mail and old pages use tables to place things.
  if (columns < 2 || dom.querySelector('table')) return cells.flat().flatMap((cell) => blocks(cell));
  const text = cells.map((row) => row.flatMap((cell) => {
    const words = inline(cell.querySelector('p, div, li') ? parted(cell) : [...cell.childNodes], true).replace(/\n/g, ' ').replace(/(?<!\\)\|/g, '\\|');
    return [words, ...Array.from({ length: Math.max(0, Math.min(20, Number(cell.getAttribute('colspan') ?? 1) - 1)) }, () => '')];
  })).filter((row) => row.some(Boolean));
  const align = (cells[1] ?? cells[0] ?? []).map((cell) => {
    const how = styleOf(cell, 'text-align') || (cell.getAttribute('align') ?? '');
    return how === 'right' || how === 'center' ? how : null;
  });
  return text.length > 0 ? [written(text, align)] : [];
}

/** The paragraphs of a cell with line breaks between them. */
function parted(cell: Element): Node[] {
  const out: Node[] = [];
  const parts = [...cell.querySelectorAll('p, div, li')].filter((one) => !one.querySelector('p, div, li'));
  parts.forEach((part, i) => out.push(...(i > 0 ? [document.createElement('br')] : []), part));
  return out;
}

const MARKED = /^(?:#{1,6} |[-+*] |\d+[.)] |> |```|~~~|\|.+\|)|\]\([^)\s]+\)|\*\*\S|^---$/m;

/** Text without any looks. Markdown stays Markdown, and in anything else a new
 * line is a new line. */
export function fromText(text: string): string {
  const clean = text.replace(/\r\n?/g, '\n');
  if (MARKED.test(clean)) return clean;
  return clean.split(/\n{2,}/).map((part) => {
    const lines = part.split('\n');
    const wrapped = lines.length > 1 && lines.slice(0, -1).every((line) => line.length > 55);
    return lines.join(wrapped ? '\n' : '\\\n');
  }).join('\n\n');
}
