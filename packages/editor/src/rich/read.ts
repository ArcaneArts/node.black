// Rich text, `.rtf`, as TextEdit, WordPad, Word and LibreOffice write it. The
// file stays the truth. This says what somebody sees, and for every letter of
// that where it is in the file, so that an edit touches nothing else.
//
// The file comes as one letter for each byte, so nothing in it can be lost.

/** How letters look. */
export interface Look {
  bold: boolean;
  italic: boolean;
  under: boolean;
  strike: boolean;
  /** Half points, as the file has them. */
  size: number;
  /** Such as `#0000ee`. Null for the color of the page. */
  color: string | null;
  back: string | null;
  /** Higher or lower than the line. */
  up: -1 | 0 | 1;
  font: string;
  link: string | null;
}

export type Align = 'left' | 'center' | 'right' | 'justify';

/** How a paragraph looks. Lengths are in twentieths of a point. */
export interface Line {
  align: Align;
  left: number;
  first: number;
  before: number;
  after: number;
  cell: boolean;
}

/** Something that is no letter and stands in the text as one. */
export interface Thing {
  is: 'dot' | 'picture' | 'cell' | 'row' | 'object';
  /** What stands there, such as the dot of a list. */
  shown: string;
}

export interface Rich {
  source: string;
  /** What somebody sees. A paragraph ends in "\n", and a thing is one `THING`. */
  text: string;
  /** Where each letter begins and ends in the file. */
  from: Uint32Array;
  to: Uint32Array;
  /** The look of each letter, in `looks`. */
  look: Uint16Array;
  looks: readonly Look[];
  /** How many letters stand in for one that not every program knows. */
  instead: Uint8Array;
  /** Where a link ends that a letter is in, or 0. */
  linkEnd: Uint32Array;
  things: ReadonlyMap<number, Thing>;
  /** One for each paragraph. */
  lines: readonly Line[];
  /** Where the last group of the file ends. New text at the end goes before it. */
  end: number;
  /** The colors of the file, by number. */
  colors: readonly (string | null)[];
  /** Where the list of colors ends, or 0 without one. */
  colorsEnd: number;
  /** Where a list of colors could go. */
  head: number;
}

export const THING = '\uE000';

/** What is in these is not for people, or not a part of the page. */
const SKIPPED = new Set(('fonttbl colortbl stylesheet info header headerl headerr headerf footer footerl footerr footerf footnote ftnsep ftnsepc ftncn aftnsep aftnsepc aftncn '
  + 'listtable listoverridetable revtbl rsidtbl generator themedata colorschememapping latentstyles datastore xmlnstbl nonshppict listpicture bkmkstart bkmkend '
  + 'atnid atnauthor atndate atnref annotation atrfstart atrfend tc xe pntext pntxta pntxtb deleted expandedcolortbl background fldinst datafield template operator xmlopen xmlattrname xmlattrvalue').split(' '));
/** Groups that say `\*` and hold something to show all the same. */
const SHOWN = new Set(['shppict', 'shpinst', 'shptxt', 'fldrslt', 'cs', 'nesttableprops']);

/** Words that are a letter. */
const LETTERS: Readonly<Record<string, string>> = {
  par: '\n', line: '\u2028', tab: '\t', emdash: '\u2014', endash: '\u2013', emspace: '\u2003', enspace: '\u2002', qmspace: '\u2005',
  bullet: '\u2022', lquote: '\u2018', rquote: '\u2019', ldblquote: '\u201c', rdblquote: '\u201d', zwj: '\u200d', zwnj: '\u200c', sect: '\n', page: '\n',
};

/** Which alphabet a font is for, as Windows numbers them. */
const CHARSETS: Readonly<Record<number, string>> = {
  0: 'windows-1252', 77: 'macintosh', 128: 'shift_jis', 129: 'euc-kr', 134: 'gbk', 136: 'big5', 161: 'windows-1253', 162: 'windows-1254', 163: 'windows-1258',
  177: 'windows-1255', 178: 'windows-1256', 186: 'windows-1257', 204: 'windows-1251', 222: 'windows-874', 238: 'windows-1250',
};
const PAGES: Readonly<Record<number, string>> = { 932: 'shift_jis', 936: 'gbk', 949: 'euc-kr', 950: 'big5', 874: 'windows-874', 10000: 'macintosh', 65001: 'utf-8' };
const pageOf = (page: number): string => PAGES[page] ?? (page >= 1250 && page <= 1258 ? `windows-${page}` : 'windows-1252');

const decoders = new Map<string, TextDecoder>();
function decoder(name: string): TextDecoder {
  let found = decoders.get(name);
  if (!found) decoders.set(name, (found = new TextDecoder(name)));
  return found;
}
/** Whether a byte is the first half of a letter. */
const isLead = (page: string, byte: number): boolean => (page === 'shift_jis' ? (byte >= 0x81 && byte <= 0x9f) || (byte >= 0xe0 && byte <= 0xfc) : (page === 'gbk' || page === 'big5' || page === 'euc-kr') && byte >= 0x81 && byte <= 0xfe);

interface State extends Omit<Look, 'font' | 'color' | 'back' | 'link'> {
  color: number;
  back: number;
  font: number;
  link: string | null;
  linkEnd: number;
  hidden: boolean;
  instead: number;
  line: Line;
  /** Nothing in this group is shown. */
  skip: boolean;
}

const PLAIN: Pick<State, 'bold' | 'italic' | 'under' | 'strike' | 'size' | 'color' | 'back' | 'up' | 'hidden'> = { bold: false, italic: false, under: false, strike: false, size: 24, color: 0, back: 0, up: 0, hidden: false };
const PARD: Line = { align: 'left', left: 0, first: 0, before: 0, after: 0, cell: false };

/** A word such as `\fs24 `, with the space that belongs to it. */
const WORD = /\\([a-zA-Z]+)(-?\d+)?( ?)/y;
const PLAINLY = /[^\\{}\r\n\x80-\xff\t\0]+/y;
const BRACE = /[\\{}]/g;

/** Where the group ends that begins at `at`: right after its last brace. */
export function endOf(source: string, at: number): number {
  let depth = 0;
  BRACE.lastIndex = at;
  for (let found = BRACE.exec(source); found; found = BRACE.exec(source)) {
    const { index } = found;
    if (found[0] === '{') depth += 1;
    else if (found[0] === '}') { depth -= 1; if (depth === 0) return index + 1; }
    else if (source.startsWith('\\bin', index)) {
      WORD.lastIndex = index;
      const word = WORD.exec(source);
      BRACE.lastIndex = word && word[1] === 'bin' ? WORD.lastIndex + Math.max(0, Number(word[2] ?? 0)) : index + 2;
    } else BRACE.lastIndex = index + 2;
  }
  return source.length;
}

const hex = (value: number) => Math.max(0, Math.min(255, value)).toString(16).padStart(2, '0');

function colorsIn(group: string): (string | null)[] {
  return group.replace(/^\{\\colortbl\s?/, '').replace(/\}$/, '').split(';').slice(0, -1).map((one) => {
    const part = (name: string) => new RegExp(`\\\\${name}(\\d+)`).exec(one)?.[1];
    const [red, green, blue] = [part('red'), part('green'), part('blue')];
    return red === undefined && green === undefined && blue === undefined ? null : `#${hex(Number(red ?? 0))}${hex(Number(green ?? 0))}${hex(Number(blue ?? 0))}`;
  });
}

function fontsIn(group: string): Map<number, { name: string; page: string | null }> {
  const fonts = new Map<number, { name: string; page: string | null }>();
  // With braces around each one, or a semicolon after it.
  for (const [, number, rest = ''] of group.matchAll(/\\f(\d+)((?:\\(?!f\d)[a-z]+-?\d* ?|\{\\\*[^{}]*\}|[^\\{};])*)/g)) {
    const charset = /\\fcharset(\d+)/.exec(rest)?.[1];
    const page = /\\cpg(\d+)/.exec(rest)?.[1];
    const name = rest.replace(/\{\\\*[^{}]*\}/g, '').replace(/\\[a-z]+-?\d* ?/g, '').trim();
    fonts.set(Number(number), { name, page: page ? pageOf(Number(page)) : charset && Number(charset) !== 1 ? (CHARSETS[Number(charset)] ?? null) : null });
  }
  return fonts;
}

export const isRich = (source: string): boolean => source.startsWith('{\\rtf');

export function read(source: string): Rich {
  const text: string[] = [];
  let length = 0;
  let room = 1024;
  let from = new Uint32Array(room);
  let to = new Uint32Array(room);
  let look = new Uint16Array(room);
  let instead = new Uint8Array(room);
  let linkEnd = new Uint32Array(room);
  const grow = () => {
    room *= 2;
    const more = <T extends Uint32Array | Uint16Array | Uint8Array>(old: T, next: T): T => { next.set(old); return next; };
    from = more(from, new Uint32Array(room));
    to = more(to, new Uint32Array(room));
    look = more(look, new Uint16Array(room));
    instead = more(instead, new Uint8Array(room));
    linkEnd = more(linkEnd, new Uint32Array(room));
  };

  let colors: (string | null)[] = [];
  let colorsEnd = 0;
  let head = 0;
  let fonts = new Map<number, { name: string; page: string | null }>();
  let ansi = 'windows-1252';
  const looks: Look[] = [];
  const known = new Map<string, number>();
  const things = new Map<number, Thing>();
  const lines: Line[] = [];
  let now: State = { ...PLAIN, font: -1, link: null, linkEnd: 0, instead: 1, line: PARD, skip: false };
  const above: State[] = [];
  let first = 0;
  let last: State | null = null;
  let lastLook = 0;

  const lookNow = (): number => {
    if (last === now) return lastLook;
    const one: Look = {
      bold: now.bold, italic: now.italic, under: now.under, strike: now.strike, size: now.size, up: now.up, link: now.link,
      color: colors[now.color] ?? null, back: colors[now.back] ?? null, font: fonts.get(now.font)?.name ?? '',
    };
    const key = JSON.stringify(one);
    let at = known.get(key);
    // More looks than fit are all like the first. No real file has them.
    if (at === undefined) known.set(key, (at = looks.length < 65_535 ? looks.push(one) - 1 : 0));
    last = now;
    return (lastLook = at);
  };
  const put = (letters: string, start: number, until: number, each = false) => {
    const end = Math.min(until, source.length);
    if (now.skip || now.hidden || letters === '') return;
    const at = lookNow();
    while (length + letters.length > room) grow();
    for (let i = 0; i < letters.length; i++) {
      from[length + i] = each ? start + i : start;
      to[length + i] = each ? start + i + 1 : end;
      look[length + i] = at;
      instead[length + i] = Math.min(255, now.instead);
      linkEnd[length + i] = now.linkEnd;
      if (letters.charCodeAt(i) === 10) lines.push(now.line);
    }
    text.push(letters);
    length += letters.length;
  };
  const thing = (it: Thing, start: number, end: number, letter = THING) => {
    if (now.skip || now.hidden) return;
    things.set(length, it);
    put(letter, start, end);
  };
  const set = (change: Partial<State>) => { now = { ...now, ...change }; };
  const line = (change: Partial<Line>) => set({ line: { ...now.line, ...change } });

  /** The letters that stand in for one, right after it. */
  const past = (start: number): number => {
    let at = start;
    for (let left = now.instead; left > 0; left--) {
      while (source[at] === '\r' || source[at] === '\n') at += 1;
      const char = source[at];
      if (char === undefined || char === '{' || char === '}') break;
      if (char !== '\\') { at += 1; continue; }
      if (source[at + 1] === "'") { at += 4; continue; }
      WORD.lastIndex = at;
      const word = WORD.exec(source);
      // Another word is not a stand-in in any file we know of.
      if (word) break;
      at += 2;
    }
    return at;
  };

  let at = 0;
  let high: { unit: number; start: number } | null = null;
  const page = () => fonts.get(now.font)?.page ?? ansi;
  while (at < source.length) {
    const start = at;
    const char = source[at];
    if (char === '{') {
      const inside = /^\{(\\\*)?\s*\\([a-zA-Z]+)(-?\d+)? ?/.exec(source.slice(at, at + 60));
      const name = inside?.[2] ?? '';
      if (name === 'colortbl' || name === 'fonttbl') {
        const end = endOf(source, at);
        const group = source.slice(at, end);
        if (name === 'fonttbl') fonts = fontsIn(group);
        else { colors = colorsIn(group); colorsEnd = end; }
        last = null;
        if (first === 0) first = end;
        head = Math.max(head, end);
        at = end;
        continue;
      }
      if (name === 'pict' || name === 'object') {
        const end = endOf(source, at);
        thing({ is: name === 'pict' ? 'picture' : 'object', shown: '' }, at, end);
        at = end;
        continue;
      }
      if (name === 'listtext' || (name === 'pntext' && !inside?.[1])) {
        const end = endOf(source, at);
        const inner = read(`{\\rtf1\\ansi${ansi === 'macintosh' ? '\\mac' : ''}${source.slice(at + 1 + name.length + 1, end - 1).replace(/^(?=[a-z\d-])/i, ' ')}}`);
        thing({ is: 'dot', shown: inner.text.trim() }, at, end);
        at = end;
        continue;
      }
      if (name === 'field') {
        above.push(now);
        const end = endOf(source, at);
        const link = /\\fldinst[^}]*?HYPERLINK\s+(?:\\\\l\s+)?"([^"]*)"/.exec(source.slice(at, Math.min(end, at + 4000)))?.[1];
        set({ link: link ?? now.link, linkEnd: link ? end : now.linkEnd });
        at += 1;
        continue;
      }
      if ((inside?.[1] && !SHOWN.has(name)) || SKIPPED.has(name)) {
        at = endOf(source, at);
        if (length === 0 && above.length === 1) head = Math.max(head, 0);
        continue;
      }
      above.push(now);
      at += 1;
      continue;
    }
    if (char === '}') {
      const before = above.pop();
      if (!before || above.length === 0) break;
      now = before;
      at += 1;
      continue;
    }
    if (char === '\r' || char === '\n' || char === '\0') { at += 1; continue; }
    if (char !== '\\') {
      PLAINLY.lastIndex = at;
      const run = PLAINLY.exec(source)?.[0];
      if (run) { at += run.length; put(run, start, at, true); continue; }
      const byte = source.charCodeAt(at);
      at += 1;
      if (byte === 9) { put('\t', start, at); continue; }
      const code = page();
      const bytes = [byte];
      if (isLead(code, byte) && at < source.length) { bytes.push(source.charCodeAt(at) & 0xff); at += 1; }
      put(decoder(code).decode(Uint8Array.from(bytes)), start, at);
      continue;
    }
    const next = source[at + 1];
    if (next === undefined) break;
    if (next === "'") {
      const code = page();
      const read1 = (from1: number) => Number.parseInt(source.slice(from1 + 2, from1 + 4), 16);
      const bytes = [read1(at)];
      at += 4;
      if (Number.isNaN(bytes[0])) continue;
      if (isLead(code, bytes[0] ?? 0)) {
        if (source[at] === '\\' && source[at + 1] === "'") { bytes.push(read1(at)); at += 4; } else if (at < source.length && !/[\\{}]/.test(source[at] ?? '')) { bytes.push(source.charCodeAt(at) & 0xff); at += 1; }
      }
      put(decoder(code).decode(Uint8Array.from(bytes.map((one) => (Number.isNaN(one) ? 63 : one)))), start, at);
      continue;
    }
    WORD.lastIndex = at;
    const word = WORD.exec(source);
    if (!word) {
      at += 2;
      if (next === '\\' || next === '{' || next === '}') put(next, start, at);
      else if (next === '~') put('\u00a0', start, at);
      else if (next === '_') put('\u2011', start, at);
      else if (next === '\n' || next === '\r') {
        // How a Mac ends a paragraph.
        if (next === '\r' && source[at] === '\n') at += 1;
        put('\n', start, at);
      }
      continue;
    }
    at = WORD.lastIndex;
    const name = word[1] ?? '';
    const number = word[2] === undefined ? undefined : Number(word[2]);
    const on = number !== 0;
    switch (name) {
      case 'u': {
        const unit = (number ?? 0) & 0xffff;
        // The space after a word is a part of it, and then the stand-ins.
        at = past(at);
        if (unit >= 0xd800 && unit < 0xdc00) { high = { unit, start }; continue; }
        if (unit >= 0xdc00 && unit < 0xe000) {
          if (high) put(String.fromCharCode(high.unit, unit), high.start, at);
          high = null;
          continue;
        }
        // A thing of ours must not come from a file.
        put(unit === 0xe000 || unit === 10 || unit === 13 ? '\ufffd' : unit === 0 ? '' : String.fromCharCode(unit), start, at);
        break;
      }
      case 'uc': set({ instead: Math.max(0, number ?? 1) }); break;
      case 'bin': at += Math.max(0, number ?? 0); break;
      case 'ansicpg': ansi = pageOf(number ?? 1252); break;
      case 'mac': ansi = 'macintosh'; break;
      case 'plain': set({ ...PLAIN, font: -1 }); break;
      case 'pard': set({ line: PARD }); break;
      case 'b': set({ bold: on }); break;
      case 'i': set({ italic: on }); break;
      case 'ul': case 'uld': case 'uldb': case 'ulw': case 'ulth': case 'uldash': case 'ulwave': set({ under: on }); break;
      case 'ulnone': set({ under: false }); break;
      case 'strike': case 'striked': set({ strike: on }); break;
      case 'v': set({ hidden: on }); break;
      case 'fs': set({ size: number && number > 0 ? number : 24 }); break;
      case 'f': set({ font: number ?? 0 }); break;
      case 'cf': set({ color: number ?? 0 }); break;
      case 'highlight': case 'cb': case 'chcbpat': set({ back: number ?? 0 }); break;
      case 'super': set({ up: on ? 1 : 0 }); break;
      case 'sub': set({ up: on ? -1 : 0 }); break;
      case 'nosupersub': set({ up: 0 }); break;
      case 'ql': line({ align: 'left' }); break;
      case 'qc': line({ align: 'center' }); break;
      case 'qr': line({ align: 'right' }); break;
      case 'qj': line({ align: 'justify' }); break;
      case 'li': case 'lin': line({ left: number ?? 0 }); break;
      case 'fi': line({ first: number ?? 0 }); break;
      case 'sb': line({ before: number ?? 0 }); break;
      case 'sa': line({ after: number ?? 0 }); break;
      case 'intbl': line({ cell: true }); break;
      case 'cell': case 'nestcell': thing({ is: 'cell', shown: '' }, start, at); break;
      case 'row': case 'nestrow': thing({ is: 'row', shown: '' }, start, at, '\n'); break;
      default: {
        const letter = Object.hasOwn(LETTERS, name) ? LETTERS[name] : undefined;
        if (letter !== undefined) put(letter, start, at);
      }
    }
  }
  lines.push(now.line);
  return {
    source, text: text.join(''), from: from.subarray(0, length), to: to.subarray(0, length), look: look.subarray(0, length), looks, instead: instead.subarray(0, length), linkEnd: linkEnd.subarray(0, length),
    things, lines, end: Math.min(at, source.length), colors, colorsEnd, head,
  };
}
