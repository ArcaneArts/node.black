// What a text says, without an editor: its headings, paragraphs and lists, and
// the words in them. A page as HTML and a message in a chat are both drawn from
// this.

import type { SyntaxNode, Tree } from '@lezer/common';
import { fileParser, messageParser } from './grammar.ts';
import { type Align, gridOf } from './grid.ts';
import { type Atom, type Format, labelOf, read, type Wrap } from './inline.ts';

export type Piece =
  | string
  | { kind: 'look'; format: Exclude<Format, 'link' | 'html'>; inside: Piece[] }
  /** One of a few harmless tags, such as "kbd". */
  | { kind: 'tag'; tag: string; inside: Piece[] }
  | { kind: 'link'; address: string; inside: Piece[] }
  | { kind: 'picture'; address: string; words: string }
  /** "[[Name]]" */
  | { kind: 'named'; name: string; words: string }
  | { kind: 'note'; label: string }
  | { kind: 'break' }
  /** HTML that is shown and not run. */
  | { kind: 'raw'; text: string };

export interface Item {
  /** Null when it has no box. */
  done: boolean | null;
  blocks: Block[];
}

export type Block =
  | { kind: 'heading'; level: number; words: Piece[] }
  | { kind: 'words'; words: Piece[] }
  /** `start` is null for bullets. */
  | { kind: 'list'; start: number | null; loose: boolean; items: Item[] }
  | { kind: 'quote'; blocks: Block[] }
  | { kind: 'code'; language: string; text: string }
  | { kind: 'table'; align: Align[]; rows: Piece[][][] }
  | { kind: 'rule' }
  | { kind: 'note'; label: string; blocks: Block[] }
  | { kind: 'raw'; text: string };

export type Addresses = ReadonlyMap<string, string>;

const DEFINITION = /^[\s>]*\[((?!\^)(?:[^\]\\]|\\.)+)\]:\s*(<[^>]*>|\S+)?(?:\s+(?:"[^"]*"|'[^']*'|\([^)]*\)))?\s*$/;

/** The names that some line gives an address to, for "[words][name]". */
export function definitions(lines: Iterable<string>): Addresses {
  const known = new Map<string, string>();
  const add = (label: string, address: string) => {
    const name = labelOf(label);
    if (!known.has(name)) known.set(name, address.replace(/^<|>$/g, ''));
  };
  /** The start of one whose address is on the next line. */
  let begun: string | null = null;
  let open = true;
  for (const line of lines) {
    if (begun !== null) {
      const address = /^[\s>]*(<[^>]*>|\S+)/.exec(line)?.[1];
      if (address) add(begun, address);
      begun = null;
      continue;
    }
    const found: RegExpExecArray | null = open && line.includes(']:') ? DEFINITION.exec(line) : null;
    if (found?.[1] && found[2]) add(found[1], found[2]);
    else if (found?.[1]) begun = found[1];
    // In the middle of a paragraph it is only words. A title may have its own line.
    open = found !== null || !/[^\s>]/.test(line) || /^#{1,6}\s/.test(line) || (open && /^\s*(?:"[^"]*"|'[^']*'|\([^)]*\))\s*$/.test(line));
  }
  return known;
}

/** Addresses that run something are not addresses. */
const safe = (address: string) => (/^\s*(?:javascript|vbscript|data):/i.test(address) ? '' : address);

/** An address that is written out: "www.example.org" and "sam@example.org". */
const whole = (words: string) => (/^www\./i.test(words) ? `https://${words}` : /^[^\s:/]+@[^\s:/]+$/.test(words) ? `mailto:${words}` : words);

/** Where a link goes. `words` is its text. */
export function addressOf(wrap: Wrap, words: string, known: Addresses): string {
  if (wrap.open === '<' || wrap.open === '') return safe(whole(words));
  const inside = /^\]\(\s*(?:<([^>]*)>|(\S*?))(?:\s[^]*)?\)$/.exec(wrap.close);
  if (inside) return safe(inside[1] ?? inside[2] ?? '');
  const label = /^\]\[([^\]]+)\]$/.exec(wrap.close)?.[1] ?? words;
  return safe(known.get(labelOf(label)) ?? '');
}

/** Where a picture is, and the words for people who cannot see it. */
export function pictureOf(src: string, known: Addresses): { address: string; words: string } {
  const found = /^!\[([^]*?)\](?:\(\s*(?:<([^>]*)>|([^\s)]*))[^]*\)|\[([^\]]*)\])?$/.exec(src);
  const words = (found?.[1] ?? '').replace(/[*_`]/g, '');
  return { address: found?.[2] ?? found?.[3] ?? known.get(labelOf(found?.[4] || found?.[1] || '')) ?? '', words };
}

const TAG = /^<(kbd|sub|sup|mark|small|u|ins)\b/i;

/** Letters with their looks, as pieces inside each other. */
export function nested(atoms: readonly Atom[], known: Addresses, breaks: boolean): Piece[] {
  const out: Piece[] = [];
  const stack: { wrap: Wrap; into: Piece[] }[] = [];
  const top = () => stack.at(-1)?.into ?? out;
  const put = (piece: Piece) => {
    const into = top();
    const last = into.at(-1);
    if (typeof piece === 'string' && typeof last === 'string') into[into.length - 1] = last + piece;
    else into.push(piece);
  };
  atoms.forEach((atom, i) => {
    const keep = stack.findIndex(({ wrap }) => !atom.wraps.includes(wrap));
    if (keep >= 0) stack.length = keep;
    for (const wrap of atom.wraps) {
      if (stack.some((one) => one.wrap === wrap)) continue;
      const inside: Piece[] = [];
      const { format } = wrap;
      if (format === 'link') {
        let last = i;
        while (atoms[last + 1]?.wraps.includes(wrap)) last++;
        put({ kind: 'link', address: addressOf(wrap, atoms.slice(i, last + 1).map((one) => one.show).join(''), known), inside });
      } else if (format === 'html') put({ kind: 'tag', tag: TAG.exec(wrap.open)?.[1]?.toLowerCase() ?? 'span', inside });
      else put({ kind: 'look', format, inside });
      stack.push({ wrap, into: inside });
    }
    const { kind, src, show } = atom;
    if (kind === 'char') put(show);
    else if (kind === 'hard' || (kind === 'soft' && breaks)) put({ kind: 'break' });
    else if (kind === 'soft') put('\n');
    else if (src.startsWith('![')) put({ kind: 'picture', ...pictureOf(src, known) });
    else if (src.startsWith('[^')) put({ kind: 'note', label: src.slice(2, -1) });
    else if (src.startsWith('[[')) {
      const [name = '', words = ''] = src.slice(2, -2).split('|');
      put({ kind: 'named', name: name.trim(), words: words.trim() || name.trim() });
    } else put({ kind: 'raw', text: src });
  });
  return out;
}

/** The parts of a text. A message has no front matter, and each new line in it
 * is one. */
export function outline(text: string, as: 'file' | 'message' = 'file'): Block[] {
  const message = as === 'message';
  const tree: Tree = (message ? messageParser : fileParser).parse(text);
  const known = message || !text.includes(']:') ? new Map<string, string>() : definitions(text.split('\n'));
  const words = (from: number, to: number, quotes: number): Piece[] => {
    // What later lines start with is not part of the words.
    const lead = new RegExp(`\\n[ \\t]*(?:>[ \\t]?){0,${quotes}}[ \\t]*`, 'g');
    return nested(read(text.slice(from, to).trimEnd().replace(lead, '\n'), (label) => known.has(label)), known, message);
  };
  const inside = (node: SyntaxNode, quotes: number): Block[] => {
    const out: Block[] = [];
    for (let child = node.firstChild; child; child = child.nextSibling) {
      const one = block(child, quotes);
      if (one) out.push(one);
    }
    return out;
  };
  const skip = (at: number) => at + (/^[ \t]*/.exec(text.slice(at))?.[0].length ?? 0);
  const code = (node: SyntaxNode) => node.getChildren('CodeText').map((one) => text.slice(one.from, one.to)).join('');
  const gapBetween = (a: SyntaxNode, b: SyntaxNode) => (text.slice(a.to, b.from).match(/\n/g)?.length ?? 0) > 1;
  const block = (node: SyntaxNode, quotes: number): Block | null => {
    const { name, from, to } = node;
    const heading = /^(ATX|Setext)Heading(\d)$/.exec(name);
    if (heading) {
      const marks = node.getChildren('HeaderMark');
      const last = marks.at(-1);
      const start = heading[1] === 'ATX' ? skip(marks[0]?.to ?? from) : from;
      const end = last && (heading[1] === 'Setext' || marks.length > 1) ? last.from : to;
      return { kind: 'heading', level: Number(heading[2]), words: words(start, Math.max(start, end), quotes) };
    }
    if (name === 'Paragraph') return { kind: 'words', words: words(from, to, quotes) };
    if (name === 'Task') return { kind: 'words', words: words(skip(node.getChild('TaskMarker')?.to ?? from), to, quotes) };
    if (name === 'BulletList' || name === 'OrderedList') {
      const all = node.getChildren('ListItem');
      const parts = (item: SyntaxNode) => {
        const found: SyntaxNode[] = [];
        for (let child = item.firstChild; child; child = child.nextSibling) if (!child.name.endsWith('Mark')) found.push(child);
        return found;
      };
      const loose = all.some((item, i) => {
        const next = all[i + 1];
        return (next && gapBetween(item, next)) || parts(item).some((part, at, list) => at > 0 && gapBetween(list[at - 1] ?? part, part));
      });
      const mark = all[0]?.getChild('ListMark');
      return {
        kind: 'list',
        start: name === 'OrderedList' && mark ? Number.parseInt(text.slice(mark.from, mark.to), 10) : null,
        loose,
        items: all.map((item) => {
          const box = item.getChild('Task')?.getChild('TaskMarker');
          return { done: box ? /x/i.test(text.slice(box.from, box.to)) : null, blocks: inside(item, quotes) };
        }),
      };
    }
    if (name === 'Blockquote') return { kind: 'quote', blocks: inside(node, quotes + 1) };
    if (name === 'FencedCode') {
      const info = node.getChild('CodeInfo');
      return { kind: 'code', language: info ? (/^\S+/.exec(text.slice(info.from, info.to))?.[0] ?? '') : '', text: code(node) };
    }
    if (name === 'CodeBlock') return { kind: 'code', language: '', text: code(node).replace(/\n+$/, '') };
    if (name === 'HorizontalRule') return { kind: 'rule' };
    if (name === 'Table') {
      const grid = gridOf(text.slice(from, to));
      if (!grid) return null;
      const cell = (words_: string) => nested(read(words_, (label) => known.has(label)), known, message);
      return { kind: 'table', align: grid.align, rows: grid.rows.map((row) => Array.from({ length: grid.columns }, (_, i) => cell(row.cells[i]?.text ?? ''))) };
    }
    if (name === 'Footnote') {
      const mark = node.getChild('FootnoteMark');
      return { kind: 'note', label: mark ? text.slice(mark.from + 2, mark.to - 2) : '', blocks: inside(node, quotes) };
    }
    if (name === 'HTMLBlock' || name === 'CommentBlock' || name === 'ProcessingInstructionBlock') return { kind: 'raw', text: text.slice(from, to) };
    return null;
  };
  return inside(tree.topNode, 0);
}

const plain = (all: readonly Piece[]): string => all.map((one) => (typeof one === 'string' ? one.replaceAll('\n', ' ') : one.kind === 'break' ? '\n' : 'inside' in one ? plain(one.inside) : 'words' in one ? one.words : '')).join('');

/** What a text says, without its marks. One line for each paragraph. */
export function wordsIn(text: string, as: 'file' | 'message' = 'message'): string {
  const lines = (all: readonly Block[]): string[] => all.flatMap((one) => {
    if (one.kind === 'words' || one.kind === 'heading') return [plain(one.words)];
    if (one.kind === 'list') return one.items.flatMap((item) => lines(item.blocks));
    if (one.kind === 'quote' || one.kind === 'note') return lines(one.blocks);
    if (one.kind === 'table') return one.rows.map((row) => row.map(plain).join(' '));
    return one.kind === 'rule' ? [] : [one.text];
  });
  return lines(outline(text, as)).join('\n');
}

/** Every link, picture and card in a text, in order. */
export function linksIn(text: string, as: 'file' | 'message' = 'message'): { address: string; words: string }[] {
  const out: { address: string; words: string }[] = [];
  const pieces = (all: readonly Piece[]) => {
    for (const one of all) {
      if (typeof one === 'string') continue;
      if (one.kind === 'link') out.push({ address: one.address, words: plain(one.inside) });
      else if (one.kind === 'picture') out.push({ address: one.address, words: one.words });
      else if ('inside' in one) pieces(one.inside);
    }
  };
  const blocks = (all: readonly Block[]) => {
    for (const one of all) {
      if (one.kind === 'words' || one.kind === 'heading') pieces(one.words);
      else if (one.kind === 'list') for (const item of one.items) blocks(item.blocks);
      else if (one.kind === 'quote' || one.kind === 'note') blocks(one.blocks);
      else if (one.kind === 'table') for (const row of one.rows) for (const cell of row) pieces(cell);
    }
  };
  blocks(outline(text, as));
  return out;
}

/** Who a message means: the addresses behind "@Dana". Each one once. */
export const mentionsIn = (text: string): string[] => [...new Set(linksIn(text).filter(({ address, words }) => words.startsWith('@') && address.startsWith('node:')).map(({ address }) => address))];
