// XML, taken apart so that two ways of writing the same thing come out equal.
// Which prefix a name has, the order of attributes, and spaces between elements
// mean nothing in a Word file. Everything else does.

const ENTITIES: Readonly<Record<string, string>> = { lt: '<', gt: '>', amp: '&', quot: '"', apos: "'" };
const XML = 'http://www.w3.org/XML/1998/namespace';
const COMPATIBLE = 'http://schemas.openxmlformats.org/markup-compatibility/2006';
const INSTANCE = 'http://www.w3.org/2001/XMLSchema-instance';
/** These hold prefixes, and a prefix can be called anything. */
const PREFIXES = new Set([`${COMPATIBLE} Ignorable`, `${COMPATIBLE} MustUnderstand`, `${COMPATIBLE} Requires`, ' Requires']);
const WORD = 'http://schemas.microsoft.com/office/word/2010/wordml';
const IDS = new Set([`${WORD} paraId`, `${WORD} textId`]);
/** How something looks. Its parts have an order that says nothing, and some
 * programs get it wrong. */
const LOOK = /^http:\/\/schemas\.openxmlformats\.org\/wordprocessingml\/2006\/main \w+Pr(?:\u0000|$)/;
/** What a field works out. Spaces around it say nothing. */
const CODE = /^http:\/\/schemas\.openxmlformats\.org\/wordprocessingml\/2006\/main (?:instrText|delInstrText)(?:\u0000|$)/;
const TAG = /^([^\s/>]+)((?:\s+[^\s=>/]+\s*=\s*(?:"[^"]*"|'[^']*'))*)\s*(\/?)$/;
const PAIR = /([^\s=]+)\s*=\s*(?:"([^"]*)"|'([^']*)')/g;

/** The text of an XML file, in whatever encoding it is. */
export function textOf(bytes: Uint8Array): string {
  const [a, b] = bytes;
  const wide = a === 0xff && b === 0xfe ? 'utf-16le' : a === 0xfe && b === 0xff ? 'utf-16be' : 'utf-8';
  return new TextDecoder(wide, { fatal: true }).decode(bytes);
}

function plain(text: string): string {
  if (!text.includes('&')) return text;
  return text.replace(/&(?:#x([0-9a-f]+)|#(\d+)|([a-z]+));/gi, (all, hex?: string, digits?: string, name?: string) => {
    if (hex) return String.fromCodePoint(parseInt(hex, 16));
    if (digits) return String.fromCodePoint(Number(digits));
    const known = ENTITIES[name ?? ''];
    if (known === undefined) throw new Error(`unknown ${all}`);
    return known;
  });
}

export interface Element {
  /** Its name and attributes, whatever way they were written. */
  head: string;
  /** What each prefix means in it. */
  names: ReadonlyMap<string, string>;
  /** Where it starts, where its contents start and end, and where it ends. */
  start: number;
  inner: number;
  outer: number;
  end: number;
  children: Element[];
  /** What stands between its children, as far as it means anything. */
  texts: string[];
  /** The same for two elements that mean the same. */
  hash: string;
}

interface Open extends Element {
  written: string;
  /** Spaces at the ends of its text count. */
  keeps: boolean;
}

/** 106 bits. This only has to tell things apart that nobody made to look alike,
 * and whatever is put together with it is compared in full afterwards. */
function hashOf(text: string): string {
  let [a, b, c, d] = [0xdeadbeef, 0x41c6ce57, 0x9e3779b9, 0x85ebca6b];
  for (let i = 0; i < text.length; i += 1) {
    const sign = text.charCodeAt(i);
    a = Math.imul(a ^ sign, 2654435761);
    b = Math.imul(b ^ sign, 1597334677);
    c = Math.imul(c ^ sign, 2246822507);
    d = Math.imul(d ^ sign, 3266489909);
  }
  return [a ^ (b >>> 15), b ^ (c >>> 13), c ^ (d >>> 16), d ^ (a >>> 14)].map((one) => (one >>> 0).toString(36)).join('.');
}

/** Reads a whole file. Fails if it is not proper XML. Paragraphs have an ID that
 * programs give out as they like, and with `ids` off it does not count. */
export function read(xml: string, ids = true): Element {
  const blank = { head: '', start: 0, inner: 0, outer: 0, end: 0, hash: '' };
  const all: Open = { ...blank, children: [], texts: [], names: new Map([['xml', XML]]), written: '', keeps: false };
  const open: Open[] = [all];
  let text = '';
  const top = (): Open => open.at(-1) ?? all;
  const flush = () => {
    const said = top().keeps && !CODE.test(top().head) ? text : text.trim();
    top().texts.push(said);
    text = '';
  };
  let at = 0;
  const until = (end: string): string => {
    const to = xml.indexOf(end, at);
    if (to < 0) throw new Error('it stops halfway');
    const part = xml.slice(at, to);
    at = to + end.length;
    return part;
  };
  const close = (one: Open) => {
    // Its own words and one short name for each child, however much is in it.
    const inside = one.texts.map((said, i) => `${said}\u0002${one.children[i]?.hash ?? ''}`);
    one.hash = hashOf([one.head, ...(LOOK.test(one.head) ? inside.sort() : inside)].join('\u0001'));
  };
  for (;;) {
    const next = xml.indexOf('<', at);
    if (next < 0) break;
    text += plain(xml.slice(at, next).replace(/\r\n?/g, '\n'));
    at = next + 1;
    if (xml.startsWith('!--', at)) { until('-->'); continue; }
    if (xml.startsWith('![CDATA[', at)) { at += 8; text += until(']]>'); continue; }
    if (xml.startsWith('?', at)) { until('?>'); continue; }
    if (xml.startsWith('!', at)) throw new Error('it has a DOCTYPE');
    flush();
    if (xml.startsWith('/', at)) {
      at += 1;
      const name = until('>').trim();
      const one = open.length > 1 ? open.pop() : undefined;
      if (one?.written !== name) throw new Error(`</${name}> does not fit`);
      one.outer = next;
      one.end = at;
      close(one);
      continue;
    }
    // A `>` may stand in the value of an attribute.
    const start = at;
    for (let quote = ''; ; at += 1) {
      const sign = xml[at];
      if (sign === undefined) throw new Error('it stops halfway');
      if (quote) { if (sign === quote) quote = ''; } else if (sign === '"' || sign === "'") quote = sign;
      else if (sign === '>') break;
    }
    const tag = TAG.exec(xml.slice(start, at));
    at += 1;
    if (!tag) throw new Error('an element is broken');
    const [, written = '', rest = '', closed] = tag;
    const above = top();
    const pairs = [...rest.matchAll(PAIR)].map(([, key = '', one, two]) => [key, plain(one ?? two ?? '')] as const);
    let names = above.names;
    for (const [key, value] of pairs) if (key === 'xmlns' || key.startsWith('xmlns:')) names = new Map(names).set(key.slice(6), value);
    const full = (one: string, plainly: boolean): string => {
      const colon = one.indexOf(':');
      if (colon < 0 && plainly) return ` ${one}`;
      const space = names.get(one.slice(0, Math.max(0, colon)));
      if (space === undefined && colon > 0) throw new Error(`nobody said what ${one} is`);
      return `${space ?? ''} ${one.slice(colon + 1)}`;
    };
    let keeps = above.keeps;
    const said: string[] = [];
    for (const [key, value] of pairs) {
      if (key === 'xmlns' || key.startsWith('xmlns:')) continue;
      const known = full(key, true);
      // What it does is in the text already.
      if (known === `${XML} space`) { keeps = value === 'preserve'; continue; }
      if (!ids && IDS.has(known)) continue;
      const means = PREFIXES.has(known) ? value.split(/\s+/).filter(Boolean).map((one) => names.get(one) ?? one).sort().join(' ') : known === `${INSTANCE} type` ? full(value, false) : value;
      said.push(`${known}=${means}`);
    }
    const one: Open = { ...blank, head: [full(written, false), ...said.sort()].join('\u0000'), names, start: next, inner: at, outer: at, end: at, children: [], texts: [], written, keeps };
    above.children.push(one);
    if (closed) {
      one.texts.push('');
      close(one);
    } else open.push(one);
  }
  text += xml.slice(at);
  flush();
  const [root, second] = all.children;
  if (open.length !== 1 || !root || second || all.texts.some(Boolean)) throw new Error('it stops halfway');
  return root;
}

/** One entry for each start, end and text, to say where two files differ. */
export function pieces(xml: string, ids = true): string[] {
  const out: string[] = [];
  const left: (Element | string)[] = [read(xml, ids)];
  for (let one = left.pop(); one !== undefined; one = left.pop()) {
    if (typeof one === 'string') { if (one) out.push(one); continue; }
    out.push(`<${one.head}`);
    left.push('/');
    for (let i = one.texts.length - 1; i >= 0; i -= 1) {
      const child = one.children[i];
      if (child) left.push(child);
      left.push(one.texts[i] ? `"${one.texts[i]}` : '');
    }
  }
  return out;
}

/** Whether two XML files mean the same. */
export function same(a: Uint8Array, b: Uint8Array, ids = true): boolean {
  if (a.length === b.length && a.every((byte, i) => byte === b[i])) return true;
  try {
    return read(textOf(a), ids).hash === read(textOf(b), ids).hash;
  } catch {
    return false;
  }
}

/** The same for a list whose order means nothing, such as which file has which
 * type. */
export function sameList(a: Uint8Array, b: Uint8Array): boolean {
  try {
    const sorted = (bytes: Uint8Array) => pieces(textOf(bytes)).filter((one) => one !== '/').sort().join('\n');
    return sorted(a) === sorted(b);
  } catch {
    return false;
  }
}
