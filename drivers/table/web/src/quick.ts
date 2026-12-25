// What somebody types to add a task: `Call Noor tomorrow 3pm @dana !high #harbor`.
//
// Everything that was understood is marked where it stands, so nobody has to
// guess what will happen. Pressing a mark says "no, that is part of the name".

/** Something that can be chosen: a priority, a status, a label. */
export interface Offer {
  /** The column it belongs to. */
  field: string;
  /** Its ID in that column. */
  id: string;
  name: string;
}

export interface Known {
  now: number;
  /** Everybody it could be for. */
  people: readonly { id: string; name: string }[];
  /** For `!`: priorities first, then every other column with one choice. */
  choices: readonly Offer[];
  /** For `#`: columns with several choices. */
  labels: readonly Offer[];
  /** The table has a date that counts. */
  dates: boolean;
  /** And it has a time. */
  times: boolean;
}

export type Mark =
  | { is: 'date'; from: number; to: number; day: string; /** Minutes after midnight. */ time?: number }
  | { is: 'person'; from: number; to: number; id: string }
  | { is: 'choice'; from: number; to: number; field: string; id: string };

export interface Quick {
  /** What is left when the marks are taken out. */
  title: string;
  marks: readonly Mark[];
}

const MONTHS = ['january', 'february', 'march', 'april', 'may', 'june', 'july', 'august', 'september', 'october', 'november', 'december'];
const DAYS = ['sunday', 'monday', 'tuesday', 'wednesday', 'thursday', 'friday', 'saturday'];
const month = `(?:${MONTHS.map((one) => (one.length > 3 ? `${one.slice(0, 3)}(?:${one.slice(3)})?` : one)).join('|')})`;
const day = `(?:${DAYS.map((one) => `${one.slice(0, 3)}(?:${one.slice(3)})?`).join('|')}|tues|thurs)`;
const TIME = String.raw`(?:\s+(?:at\s+)?(\d{1,2})(?::(\d{2}))?\s?(am|pm)|\s+(?:at\s+)?(\d{1,2}):(\d{2}))?`;
const EDGE = String.raw`(?<![\p{L}\p{N}@#!/.:-])`;
const END = String.raw`(?![\p{L}\p{N}/:-])`;

/** Every way to write a day, with what it means. */
const WAYS: readonly [pattern: string, means: (found: string[], today: Date) => Date | undefined][] = [
  ['(today|tonight)', (_, today) => today],
  ['(tomorrow|tmr)', (_, today) => plus(today, 1)],
  [String.raw`((?:the\s+)?day\s+after\s+tomorrow)`, (_, today) => plus(today, 2)],
  [String.raw`(?:on\s+)?(?:(next|this)\s+)?(${day})`, ([, name = ''], today) => {
    const to = DAYS.findIndex((one) => one.startsWith(name.slice(0, 3).toLowerCase()));
    return plus(today, (to - today.getDay() + 7) % 7 || 7);
  }],
  [String.raw`next\s+(week|month|year)`, ([unit = ''], today) => shift(today, 1, unit)],
  [String.raw`in\s+(\d{1,3}|an?|one|two|three)\s+(day|week|month|year)s?`, ([many = '', unit = ''], today) => shift(today, { a: 1, an: 1, one: 1, two: 2, three: 3 }[many.toLowerCase()] ?? Number(many), unit)],
  [String.raw`(?:on\s+)?(\d{4})-(\d{2})-(\d{2})`, ([y, m, d]) => exact(Number(y), Number(m), Number(d))],
  [String.raw`(?:on\s+)?(\d{1,2})\.(\d{1,2})\.(\d{4})?`, ([d, m, y], today) => ahead(Number(d), Number(m), y, today)],
  [String.raw`(?:on\s+)?(\d{1,2})(?:st|nd|rd|th)?\s+(?:of\s+)?(${month})(?:\s+(\d{4}))?`, ([d, m = '', y], today) => ahead(Number(d), monthOf(m), y, today)],
  [String.raw`(?:on\s+)?(${month})\s+(\d{1,2})(?:st|nd|rd|th)?(?:,?\s+(\d{4}))?`, ([m = '', d, y], today) => ahead(Number(d), monthOf(m), y, today)],
];
const COMPILED = WAYS.map(([pattern, means]) => ({ find: new RegExp(`${EDGE}${pattern}${TIME}${END}`, 'giu'), means }));
const ONLY_TIME = new RegExp(String.raw`${EDGE}(?:at\s+)?(?:(\d{1,2})(?::(\d{2}))?\s?(am|pm)|(\d{1,2}):(\d{2}))${END}`, 'giu');

const monthOf = (name: string): number => MONTHS.findIndex((one) => one.startsWith(name.slice(0, 3).toLowerCase())) + 1;
const plus = (from: Date, days: number): Date => new Date(from.getFullYear(), from.getMonth(), from.getDate() + days);
/** The same day one month later, or the last one of a shorter month. */
function shift(from: Date, many: number, unit: string): Date {
  const what = unit.toLowerCase();
  if (what === 'day' || what === 'week') return plus(from, many * (what === 'week' ? 7 : 1));
  const months = many * (what === 'year' ? 12 : 1);
  const last = new Date(from.getFullYear(), from.getMonth() + months + 1, 0).getDate();
  return new Date(from.getFullYear(), from.getMonth() + months, Math.min(from.getDate(), last));
}
function exact(y: number, m: number, d: number): Date | undefined {
  const at = new Date(y, m - 1, d);
  return at.getMonth() === m - 1 && at.getDate() === d ? at : undefined;
}
/** Without a year it is the next time that day comes. */
function ahead(d: number, m: number, y: string | undefined, today: Date): Date | undefined {
  if (y !== undefined) return exact(Number(y), m, d);
  const at = exact(today.getFullYear(), m, d);
  return at && at < plus(today, 0) ? exact(today.getFullYear() + 1, m, d) : at;
}
/** Minutes after midnight, or null if there is no such time. */
function minutes([h12, m12, half, h24, m24]: (string | undefined)[]): number | null | undefined {
  if (h12 !== undefined) {
    const hour = Number(h12);
    if (hour < 1 || hour > 12 || Number(m12 ?? 0) > 59) return null;
    return ((hour % 12) + (half?.toLowerCase() === 'pm' ? 12 : 0)) * 60 + Number(m12 ?? 0);
  }
  if (h24 === undefined) return undefined;
  return Number(h24) < 24 && Number(m24) < 60 ? Number(h24) * 60 + Number(m24) : null;
}
export const written = (at: Date): string => `${String(at.getFullYear()).padStart(4, '0')}-${String(at.getMonth() + 1).padStart(2, '0')}-${String(at.getDate()).padStart(2, '0')}`;

/** The date in a text. If there are several it is the last one, because that is
 * where people put it: "Prepare the friday meeting tomorrow". */
function dateIn(text: string, known: Known, skip: (mark: Mark) => boolean): Mark | undefined {
  const today = plus(new Date(known.now), 0);
  const found: Mark[] = [];
  for (const { find, means } of COMPILED) {
    for (const one of text.matchAll(find)) {
      const groups = one.slice(1);
      const time = minutes(groups.slice(-5));
      const at = means(groups.slice(0, -5) as string[], today);
      if (!at || time === null) continue;
      found.push({ is: 'date', from: one.index, to: one.index + one[0].length, day: written(at), ...(known.times && time !== undefined && { time }) });
    }
  }
  if (known.times) {
    for (const one of text.matchAll(ONLY_TIME)) {
      const time = minutes(one.slice(1));
      if (time === null || time === undefined) continue;
      // A time that has passed today means tomorrow.
      const now = new Date(known.now);
      const late = time <= now.getHours() * 60 + now.getMinutes();
      found.push({ is: 'date', from: one.index, to: one.index + one[0].length, day: written(late ? plus(today, 1) : today), time });
    }
  }
  // The longest of those that share a place: "24 dec 2026" and not "24 dec".
  const whole = found.filter((one) => !skip(one) && !found.some((other) => other !== one && other.from <= one.from && other.to >= one.to && other.to - other.from > one.to - one.from));
  return whole.sort((a, b) => b.from - a.from)[0];
}

const plain = (text: string): string => text.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase();

/** Whoever or whatever a word after `@`, `!` or `#` means: the whole name if it
 * is there, and otherwise the start of one, if that is only one. */
function named<T extends { name: string }>(all: readonly T[], text: string): { one: T; length: number } | undefined {
  const typed = plain(text);
  const whole = all.filter(({ name }) => typed.startsWith(plain(name)) && !/^[\p{L}\p{N}]/u.test(text.slice(name.length))).sort((a, b) => b.name.length - a.name.length)[0];
  if (whole) return { one: whole, length: whole.name.length };
  const word = /^[\p{L}\p{N}_-]+/u.exec(text)?.[0] ?? '';
  if (word === '') return undefined;
  const start = plain(word);
  const same = all.filter(({ name }) => plain(name).split(/\s+/)[0] === start);
  const first = same.length > 0 ? same : all.filter(({ name }) => plain(name).startsWith(start));
  return first.length === 1 || same.length > 0 || (first.length > 1 && 'field' in first[0]!) ? { one: first[0]!, length: word.length } : undefined;
}

/** Reads it. `not` has what somebody said is part of the name, as it was typed. */
export function readQuick(text: string, known: Known, not: ReadonlySet<string> = new Set()): Quick {
  const skip = (mark: Mark) => not.has(text.slice(mark.from, mark.to));
  const marks: Mark[] = [];
  const once = new Set<string>();
  for (const { 0: sign, index } of text.matchAll(/(?<![\p{L}\p{N}])[@!#](?=[\p{L}\p{N}])/gu)) {
    const rest = text.slice(index + 1);
    const found = sign === '@' ? named(known.people, rest) : named(sign === '!' ? known.choices : known.labels, rest);
    if (!found) continue;
    const place = { from: index, to: index + 1 + found.length };
    const { one } = found;
    const mark: Mark = 'field' in one ? { is: 'choice', ...place, field: (one as Offer).field, id: one.id } : { is: 'person', ...place, id: one.id };
    // One priority, and each person and label once.
    const what = sign === '!' ? `!${(one as Offer).field}` : `${sign}${one.id}`;
    if (skip(mark) || once.has(what)) continue;
    once.add(what);
    marks.push(mark);
  }
  const free = (mark: Mark) => !marks.some((one) => mark.from < one.to && mark.to > one.from);
  const date = known.dates ? dateIn(text, known, (mark) => skip(mark) || !free(mark)) : undefined;
  if (date) marks.push(date);
  marks.sort((a, b) => a.from - b.from);
  let [title, at] = ['', 0];
  const add = (part: string) => {
    // Where a mark was taken out, the space before it goes with it: "x #boat!"
    title = /^[,.;:!?](?!\S)/.test(part) ? title.trimEnd() + part : title + part;
  };
  for (const mark of marks) {
    add(text.slice(at, mark.from));
    at = mark.to;
  }
  add(text.slice(at));
  return { title: title.replace(/\s+/g, ' ').trim(), marks };
}
