// The variables in a `.env` file. The text of the file stays the truth: a change
// replaces the few letters it is about, and everything else comes out exactly as
// it went in, with its comments, quotes and line ends.
//
// There is no standard. Where the programs that read these files differ, this
// reads them the way most do, and writes what all of them read the same.

export interface Variable {
  /** Its name and which one with that name it is, so that it is still the same
   * one after somebody else changed the file. */
  id: string;
  name: string;
  /** What a program gets, without the quotes. */
  value: string;
  /** One with the same name comes later, and that one counts. */
  over: boolean;
}

type Quote = '' | "'" | '"' | '`';
/** Where things are in the text. */
interface Spot extends Variable {
  /** The first letter of its line, and the one after its line break. */
  start: number;
  end: number;
  /** The name. */
  nameAt: number;
  /** The value, with its quotes. */
  from: number;
  to: number;
  quote: Quote;
}

const HEAD = /[ \t]*(?:export[ \t]+)?([\w.-]+)[ \t]*(?:=|:(?=[ \t]))[ \t]*/y;
/** What may follow a closing quote. */
const REST = /[ \t]*(?:#[^\r\n]*)?(?=\r|\n|$)/y;
const LINE = /[^\r\n]*(?:\r\n|\r|\n|$)/y;

const matchAt = (pattern: RegExp, text: string, at: number): RegExpExecArray | null => {
  pattern.lastIndex = at;
  return pattern.exec(text);
};
const isQuote = (letter: string | undefined): letter is Exclude<Quote, ''> => letter === "'" || letter === '"' || letter === '`';

/** The place after the closing quote, or nothing if there is none. A quote after
 * a backslash only closes if nothing else does, as in `'C:\'`. */
function closing(text: string, from: number, quote: string): number | undefined {
  let second: number | undefined;
  for (let at = from + 1; at < text.length; at++) {
    if (text[at] === '\\' && at + 1 < text.length) {
      at += 1;
      if (text[at] === quote && matchAt(REST, text, at + 1)) second = at + 1;
      continue;
    }
    if (text[at] === quote) return matchAt(REST, text, at + 1) ? at + 1 : second;
  }
  return second;
}

const ESCAPED: Readonly<Record<string, string>> = { n: '\n', r: '\r', t: '\t', '"': '"', '\\': '\\', $: '$', '`': '`' };
const lines = (text: string): string => text.replace(/\r\n?/g, '\n');
/** Only double quotes have signs with a meaning of their own. */
const read = (inside: string, quote: Quote): string => (quote === '"' ? lines(inside).replace(/\\([nrt"\\$`])/g, (_, letter: string) => ESCAPED[letter] ?? letter) : quote ? lines(inside) : inside);

function spotsIn(text: string): Spot[] {
  const out: Spot[] = [];
  const many = new Map<string, number>();
  for (let at = text.startsWith('\uFEFF') ? 1 : 0; at < text.length;) {
    const head = matchAt(HEAD, text, at);
    const name = head?.[1];
    if (!head || name === undefined) {
      at = matchAt(LINE, text, at) ? LINE.lastIndex : text.length;
      continue;
    }
    const from = at + head[0].length;
    const first = text[from];
    let quote: Quote = isQuote(first) ? first : '';
    let to = quote ? closing(text, from, quote) : undefined;
    if (to === undefined) {
      quote = '';
      const bare = /[^\r\n]*/y;
      const said = matchAt(bare, text, from)?.[0] ?? '';
      // A sign for a comment only counts after a space, or there is nothing else.
      to = from + said.replace(/(?:^|[ \t])#.*$/, '').trimEnd().length;
    }
    matchAt(LINE, text, to);
    const end = LINE.lastIndex;
    const nth = (many.get(name) ?? 0) + 1;
    many.set(name, nth);
    out.push({ id: `${name}#${nth}`, name, value: read(quote ? text.slice(from + 1, to - 1) : text.slice(from, to), quote), over: false, start: at, end, nameAt: at + head[0].indexOf(name, head[0].match(/^[ \t]*(?:export[ \t]+)?/)?.[0].length ?? 0), from, to, quote });
    at = end;
  }
  for (const one of out) one.over = one.id !== `${one.name}#${many.get(one.name)}`;
  return out;
}

export const variablesIn = (text: string): Variable[] => spotsIn(text).map(({ id, name, value, over }) => ({ id, name, value, over }));

/** How most lines end, and how a new one will. */
function endOf(text: string): string {
  const windows = text.match(/\r\n/g)?.length ?? 0;
  const others = (text.match(/\n/g)?.length ?? 0) - windows;
  return windows > others ? '\r\n' : '\n';
}

/** Read the same by every program, without quotes. `spaces` where the value
 * before had some as well. */
const isPlain = (value: string, spaces: boolean): boolean => value === '' || (/^[^\s'"`#$\\](?:[^\r\n#$\\`]*[^\s#$\\`])?$/.test(value) && (spaces || !/\s/.test(value)));

/** A value as it stands in the file. It keeps the quotes that are there, as long
 * as the value can stand in them as it is. */
function written(value: string, end: string, was?: { quote: Quote; said: string }): string {
  const within = (quote: Quote, inside = value) => `${quote}${inside.replaceAll('\n', end)}${quote}`;
  const fits: Readonly<Record<Quote, () => boolean>> = {
    '': () => isPlain(value, was?.quote === '' && /\s/.test(was.said)),
    "'": () => !value.includes("'") && !value.endsWith('\\'),
    '"': () => !/["\\$`]/.test(value) && !(value.includes('\n') && was?.said.includes('\\n')),
    '`': () => was?.quote === '`' && !value.includes('`') && !value.endsWith('\\'),
  };
  // Somebody who writes a line break as a sign keeps doing so.
  const signs = value.includes('\n') && was?.quote === '"' && !/[\r\n]/.test(was.said);
  const order: Quote[] = signs ? [] : [was?.quote ?? '', '', "'", '"'];
  const quote = order.find((one) => fits[one]());
  if (quote !== undefined) return within(quote);
  const safe = value.replace(/[\\"$`]/g, '\\$&').replaceAll('\r', '\\r').replaceAll('\t', '\\t');
  return within('"', was && !signs && /[\r\n]/.test(was.said) ? safe : safe.replaceAll('\n', '\\n'));
}

const put = (text: string, from: number, to: number, what: string): string => text.slice(0, from) + what + text.slice(to);

/** The text with another value for one of them. The same text if that is what it
 * is already, or if there is no such variable. */
export function withValue(text: string, id: string, value: string): string {
  const one = spotsIn(text).find((spot) => spot.id === id);
  if (!one || one.value === lines(value)) return text;
  const said = text.slice(one.from, one.to);
  // `NAME: value` is no value without the space.
  return put(text, one.from, one.to, written(lines(value), endOf(text), { quote: one.quote, said }));
}

/** The text with another name for one of them. */
export function withName(text: string, id: string, name: string): string {
  const one = spotsIn(text).find((spot) => spot.id === id);
  return one ? put(text, one.nameAt, one.nameAt + one.name.length, name) : text;
}

/** The text with one more at its end. */
export function withNew(text: string, name: string, value: string): string {
  const end = endOf(text);
  const gap = text === '' || text === '\uFEFF' || /[\r\n]$/.test(text) ? '' : end;
  return `${text}${gap}${name}=${written(lines(value), end)}${end}`;
}

/** The text without some of them, and without the lines they were on. */
export function without(text: string, ids: ReadonlySet<string>): string {
  return spotsIn(text).filter((spot) => ids.has(spot.id)).reduceRight((now, { start, end }) => put(now, start, end, ''), text);
}

/** What is wrong with a name, or nothing. */
export function wrongName(name: string): string | undefined {
  if (name === '') return 'It needs a name';
  if (!/^[\w.-]+$/.test(name)) return 'Only letters, digits, _ . and - fit in a name';
  return undefined;
}

/** Some of them as a file of their own. */
export const asFile = (all: readonly Pick<Variable, 'name' | 'value'>[]): string => all.reduce((text, one) => withNew(text, one.name, one.value), '');
