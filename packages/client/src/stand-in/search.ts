// Searching in the made-up organization. It understands the same words as
// `nbk-search` and goes through everything each time, which is fine for a few
// thousand things. It guesses nothing, and its order is simpler.

import type { Answer, Hit, Input } from '../generated.ts';

/** Something that can be found, with everything a question can be about. */
export interface Findable {
  ref: Hit['ref'];
  entry: Hit['entry'];
  title: string;
  /** The title only says what it is, and is not what somebody looks for. */
  untitled?: true;
  /** All of its text. A form feed starts a new page, and the line after it is
   * what that is called. */
  text: string;
  when: number | null;
  /** When it last changed, for the order and for days. */
  changed: number;
  by: Hit['by'];
  from: string | null;
  /** What a driver says about it: `{ has: ['file'], done: true }`. */
  facts: Readonly<Record<string, unknown>>;
  /** What the folders above it are called, from the top. */
  above: readonly string[];
}

const DAY = 86_400_000;
const LONGEST = 220;
const BEFORE = 50;

const plain = (text: string): string => text.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase();
/** One letter for each letter of the text, so that places stay the same. */
const folded = (text: string): string => [...text.normalize('NFC')].map((one) => (plain(one).length === one.length ? plain(one) : one)).join('');
const wordsOf = (text: string): string[] => plain(text).match(/[\p{L}\p{N}]+/gu) ?? [];
/** `files` and `file` are the same fact. */
const single = (name: string): string => (name.length > 3 && name.endsWith('s') && !name.endsWith('ss') ? name.slice(0, -1) : name);

interface Term { text: string; quoted: boolean }
interface Asked {
  terms: Term[];
  not: Term[];
  facts: { name: string; value: string; not: boolean }[];
  places: string[];
  kinds: string[];
  from: number;
  to: number;
}

/** The first moment of a day, month or year, and the first after it. */
function daysOf(value: string, now: number, ahead: number): [number, number] | null {
  const shift = ahead * 60_000;
  const today = Math.floor((now + shift) / DAY) * DAY;
  const near = { yesterday: -DAY, today: 0, tomorrow: DAY }[value.toLowerCase()];
  if (near !== undefined) return [today + near - shift, today + near + DAY - shift];
  const read = /^(\d{4})(?:-(\d{1,2})(?:-(\d{1,2}))?)?$/.exec(value);
  if (!read) return null;
  const [year = 0, month, day] = read.slice(1).map((one) => (one === undefined ? undefined : Number(one)));
  const from = Date.UTC(year, (month ?? 1) - 1, day ?? 1);
  const to = day ? from + DAY : month ? Date.UTC(year, month, 1) : Date.UTC(year + 1, 0, 1);
  return [from - shift, to - shift];
}

function read(text: string, now: number, ahead: number): Asked {
  const out: Asked = { terms: [], not: [], facts: [], places: [], kinds: [], from: -Infinity, to: Infinity };
  for (const [, minus, key = '', quote, bare = ''] of text.matchAll(/(-(?=[\p{L}\p{N}"]))?(?:(?!node:|https?:)(\p{L}[\p{L}\p{N}_]*):(?!\/\/))?(?:"([^"]*)"?|(\S+))?/gu)) {
    const value = quote ?? bare;
    const not = minus !== undefined;
    const name = key.toLowerCase();
    if (value === '') continue;
    const days = name && !not ? daysOf(value, now, ahead) : null;
    if (name === '') (not ? out.not : out.terms).push({ text: value, quoted: quote !== undefined });
    else if (name === 'in' && !not) out.places.push(value);
    else if ((name === 'kind' || name === 'type') && !not) out.kinds.push(value.toLowerCase());
    else if (['before', 'after', 'since', 'on'].includes(name) && days) {
      if (name !== 'before') out.from = Math.max(out.from, days[0]);
      if (name !== 'after' && name !== 'since') out.to = Math.min(out.to, name === 'on' ? days[1] : days[0]);
    } else out.facts.push({ name: name === 'by' ? 'from' : name, value, not });
  }
  return out;
}

/** Where a term is in a text. */
function places(term: Term, text: string): [number, number][] {
  const words = wordsOf(term.text);
  if (words.length === 0) return [];
  const last = term.quoted ? '(?![\\p{L}\\p{N}])' : '';
  const find = new RegExp(`(?<![\\p{L}\\p{N}])${words.join('[^\\p{L}\\p{N}]+')}${last}`, 'gu');
  return [...folded(text).matchAll(find)].map((one) => [one.index, one.index + one[0].length]);
}

function holds(one: Findable, { name, value }: { name: string; value: string }): boolean {
  const { facts } = one;
  if (name === 'has' || name === 'is') {
    const what = single(value.toLowerCase());
    const has = facts.has;
    const it = facts[what] ?? facts[value.toLowerCase()];
    return (Array.isArray(has) && has.some((each) => single(String(each)) === what)) || (it !== undefined && it !== null && it !== false && it !== '');
  }
  const said = name === 'from' ? [one.by?.id, one.by?.name, one.from] : [facts[name]].flat();
  const all = said.flatMap((each) => (each === undefined || each === null ? [] : wordsOf(String(each))));
  return wordsOf(value).every((word) => all.some((each) => each.startsWith(word)));
}

/** Whether the folders above it are called this, in this order. */
function isIn(one: Findable, place: string): boolean {
  let at = 0;
  const wanted = place.split('/').map(plain).filter(Boolean);
  for (const name of one.above.map(plain)) if (at < wanted.length && name.startsWith(wanted[at] ?? '')) at += 1;
  return at === wanted.length;
}

/** The piece of a text to show, with the marks in it. */
function piece(text: string, marks: readonly [number, number][]): Pick<Hit, 'text' | 'marks' | 'at' | 'page'> {
  if (text === '') return { text: '', marks: [], at: null, page: null };
  const [first] = marks;
  const near = first ? text.slice(Math.max(0, first[0] - BEFORE), first[0]) : '';
  const cut = Math.max(near.lastIndexOf('\n'), near.lastIndexOf('. ') + 1);
  const from = first ? first[0] - near.length + (cut > 0 ? cut + 1 : first[0] <= BEFORE ? 0 : near.indexOf(' ') + 1) : 0;
  let out = from > 0 ? '…' : '';
  /** Where each letter went. Spaces and line breaks in a row become one. */
  const went = new Map<number, number>();
  let i = from;
  for (; i < text.length && out.length < LONGEST; i += 1) {
    went.set(i, out.length);
    const letter = text[i] ?? '';
    if (!/[\s\f]/.test(letter)) out += letter;
    else if (out !== '' && !/[ …]$/.test(out)) out += ' ';
  }
  went.set(i, out.length);
  const shown = marks.flatMap(([a, b]): [number, number][] => {
    const [start, end] = [went.get(a), went.get(b)];
    return start === undefined || end === undefined ? [] : [[start, end]];
  });
  const before = first ? text.slice(0, first[0]) : '';
  const start = before.lastIndexOf('\f');
  const page = start < 0 ? null : { number: before.split('\f').length - 1, name: (text.slice(start + 1).split('\n')[0] ?? '').trim() };
  return { text: out.trimEnd() + (i < text.length ? '…' : ''), marks: shown, at: from, page };
}

/** Everything that fits, best first. `all` has only what whoever asks can open. */
export function search(all: Iterable<Findable>, input: Input<'search'>, now: number): Answer<'search'>['items'] {
  const asked = read(input.text, now, input.ahead ?? 0);
  if (input.has) asked.facts.push({ name: 'has', value: input.has, not: false });
  if (input.from != null) asked.from = Math.max(asked.from, input.from);
  if (input.to != null) asked.to = Math.min(asked.to, input.to);
  const narrowed = asked.facts.length + asked.places.length + asked.kinds.length > 0 || asked.from > -Infinity || asked.to < Infinity || input.by != null || input.kind != null;
  if (asked.terms.length === 0 && !narrowed) return [];
  const found: { hit: Hit; score: number }[] = [];
  for (const one of all) {
    const at = one.when ?? one.changed;
    if (at < asked.from || at >= asked.to) continue;
    if (input.kind != null && one.entry.kind !== input.kind) continue;
    // With what people say there, unlike `kind`.
    if (input.kinds != null && !input.kinds.includes(one.entry.kind)) continue;
    if (input.by != null && one.by?.id !== input.by) continue;
    // A comment on a file is not a file.
    if (one.facts.comment === true && (input.kind != null || asked.kinds.length > 0)) continue;
    if (asked.kinds.length > 0 && !asked.kinds.some((kind) => one.entry.kind.startsWith(kind))) continue;
    if (!asked.places.every((place) => isIn(one, place)) || !asked.facts.every((fact) => holds(one, fact) !== fact.not)) continue;
    const who = `${one.by?.name ?? ''} ${one.from ?? ''}`;
    if (asked.not.some((term) => places(term, one.title).length + places(term, one.text).length > 0)) continue;
    const where = asked.terms.map((term) => ({ title: one.untitled ? [] : places(term, one.title), text: places(term, one.text), who: places(term, who) }));
    if (where.some((each) => each.title.length + each.text.length + each.who.length === 0)) continue;
    const inTitle = where.filter((each) => each.title.length > 0).length;
    const byPlace = (marks: [number, number][]) => marks.sort((a, b) => a[0] - b[0]);
    const text = piece(one.text, byPlace(where.flatMap((each) => each.text)));
    found.push({
      hit: { ref: one.ref, entry: one.entry, title: one.title, title_marks: byPlace(where.flatMap((each) => each.title)), ...text, when: one.when, by: one.by, from: one.from },
      score: inTitle * 3 + (inTitle > 0 ? 3 / wordsOf(one.title).length : 0) - Math.min(2, (now - at) / (200 * DAY)),
    });
  }
  return found.sort((a, b) => b.score - a.score || (a.hit.ref < b.hit.ref ? -1 : 1)).map(({ hit }) => hit);
}
