// What a line of a log says about itself: when it was written, and how bad it
// is. Programs all write this in their own way, so these are the ways seen in
// real logs. What is not certain is left alone, because lines are folded by it.

export type Level = 'error' | 'warn' | 'info' | 'debug' | 'trace';

export interface When {
  /** Where the time stands in the line. */
  from: number;
  to: number;
  /** In milliseconds, with a fraction if it is that exact. */
  at: number;
  /** What it lacks: a day, or everything but the seconds since a start. */
  lacks?: 'day' | 'start';
  /** It names its time zone. Without one it is the clock of whoever wrote it. */
  zoned: boolean;
}

const MONTHS = ['jan', 'feb', 'mar', 'apr', 'may', 'jun', 'jul', 'aug', 'sep', 'oct', 'nov', 'dec'];
const MONTH = '(?:Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec)';
const CLOCK = '(?<h>\\d{2}):(?<m>\\d{2}):(?<s>\\d{2})(?:[.,](?<f>\\d{1,9}))?';
const ZONE = '(?:\\s?(?<z>Z|UTC|GMT|[+-]\\d{2}:?\\d{2})(?![\\w:]))?';
const DAYS = '(?:Mon|Tue|Wed|Thu|Fri|Sat|Sun)';

/** From most to least that a time can say. */
const TIMES = [
  `(?<y>\\d{4})([-/.])(?<mo>\\d{2})\\2(?<d>\\d{2})(?:[T_]|\\s{1,2}|:)${CLOCK}${ZONE}`,
  `(?<y>\\d{4})(?<mo>\\d{2})(?<d>\\d{2})T?(?<h>\\d{2})(?<m>\\d{2})(?<s>\\d{2})(?<z>Z)`,
  `(?<d>\\d{2})/(?<mon>${MONTH})/(?<y>\\d{4}):${CLOCK}${ZONE}`,
  `(?<d>\\d{2})[- ]?(?<mon>${MONTH})[- ]?(?<y>\\d{4}) ${CLOCK}${ZONE}`,
  `${DAYS},? (?<mon>${MONTH})\\s{1,2}(?<d>\\d{1,2}) ${CLOCK} (?<y>\\d{4})`,
  `${DAYS}, (?<d>\\d{2}) (?<mon>${MONTH}) (?<y>\\d{4}) ${CLOCK}${ZONE}`,
  `(?<d>\\d{2})\\.(?<mo>\\d{2})\\.(?<y>\\d{4}),? ${CLOCK}`,
  `(?<mo>\\d{1,2})/(?<d>\\d{1,2})/(?<y>\\d{4}),? (?<h>\\d{1,2}):(?<m>\\d{2}):(?<s>\\d{2}) ?(?<half>[AP]M)`,
  `(?<mon>${MONTH})\\s{1,2}(?<d>\\d{1,2}) ${CLOCK}`,
  `(?<mo>\\d{2})-(?<d>\\d{2}) ${CLOCK}`,
  CLOCK,
].map((one) => new RegExp(`^${one}(?![\\d:])`));

/** What may stand before the time: a priority, the name of a container, one
 * bracket. */
const BEFORE = /^(?:<\d{1,3}>1? ?)?(?:[\w.-]{1,60} +\| )?[[({]?/;
/** `E1225 14:03:01.123456`, as Go and Kubernetes write it. */
const GLOG = new RegExp(`^[IWEF](?<mo>\\d{2})(?<d>\\d{2}) ${CLOCK}(?![\\d:])`);
/** `[12345.678901]`, since the computer started. */
const SINCE = /^\[\s*(\d{1,9}\.\d{6})\] /;
/** Whoever asked, and then the time in brackets, as web servers write it. */
const ACCESS = /^\S{1,80} \S{1,80} [^[\]"]{1,80}\[(?=\d{2}\/)/;
/** As JSON or `time=…`. The name says that it is one, so a number will do. */
const NAMED = /(?:"(?:time|ts|timestamp|@timestamp|datetime|date|eventTime|asctime)"\s*:\s*"?|(?:^|\s)(?:time|ts|timestamp)="?)/;
const NUMBER = /^(\d{10})(\.\d{1,9})?(?![\d.])|^(\d{13})(?!\d)/;

function timeIn(text: string, year: number): Omit<When, 'from' | 'to'> & { long: number } | undefined {
  for (const [i, one] of TIMES.entries()) {
    const found = one.exec(text);
    if (!found) continue;
    const it = found.groups as Record<string, string | undefined>;
    const clock = { h: Number(it.h) + (it.half ? (it.half === 'PM' ? 12 : 0) - (Number(it.h) === 12 ? 12 : 0) : 0), m: Number(it.m), s: Number(it.s) };
    if (clock.h > 24 || clock.m > 59 || clock.s > 60) continue;
    const ms = ((clock.h * 60 + clock.m) * 60 + clock.s) * 1000 + (it.f ? Number(`0.${it.f}`) * 1000 : 0);
    const long = found[0].length;
    if (i === TIMES.length - 1) return { at: ms, lacks: 'day', zoned: false, long };
    const month = it.mon ? MONTHS.indexOf(it.mon.toLowerCase()) : Number(it.mo) - 1;
    const day = Number(it.d);
    if (month < 0 || month > 11 || day < 1 || day > 31) continue;
    const zone = it.z && /^[+-]/.test(it.z) ? (it.z.startsWith('-') ? -1 : 1) * (Number(it.z.slice(1, 3)) * 60 + Number(it.z.slice(-2))) : 0;
    return { at: Date.UTC(Number(it.y ?? year), month, day) + ms - zone * 60_000, zoned: it.z !== undefined, long };
  }
  return undefined;
}

/** When a line was written, if it certainly says so. `year` is for the many logs
 * that leave it out. */
export function whenIn(text: string, year: number): When | undefined {
  const since = SINCE.exec(text);
  if (since?.[1]) {
    const from = since[0].indexOf(since[1]);
    return { from, to: from + since[1].length, at: Math.round(Number(since[1]) * 1e6) / 1000, lacks: 'start', zoned: false };
  }
  const glog = GLOG.exec(text);
  if (glog?.groups) {
    const it = glog.groups;
    const ms = ((Number(it.h) * 60 + Number(it.m)) * 60 + Number(it.s)) * 1000 + Number(`0.${it.f ?? 0}`) * 1000;
    return { from: 1, to: glog[0].length, at: Date.UTC(year, Number(it.mo) - 1, Number(it.d)) + ms, zoned: false };
  }
  for (const start of [BEFORE, ACCESS]) {
    const from = start.exec(text)?.[0].length;
    if (from === undefined) continue;
    const { long, ...found } = timeIn(text.slice(from, from + 48), year) ?? { long: 0 };
    if ('at' in found) return { ...found, from, to: from + long } as When;
  }
  const head = text.slice(0, 4000);
  const named = /^\s*\{|\w=/.test(head) ? NAMED.exec(head) : null;
  if (named) {
    const from = named.index + named[0].length;
    const rest = head.slice(from, from + 48);
    const { long, ...found } = timeIn(rest, year) ?? { long: 0 };
    if ('at' in found) return { ...found, from, to: from + long } as When;
    const number = NUMBER.exec(rest);
    if (number) return { from, to: from + number[0].length, at: number[3] ? Number(number[3]) : Number(number[0]) * 1000, zoned: true };
  }
  return undefined;
}

export interface Said {
  level: Level;
  /** Where the word stands that says so, if one does. */
  from?: number;
  to?: number;
}

const WORDS: Readonly<Record<Level, string>> = {
  error: 'FATAL CRITICAL CRIT EMERG EMERGENCY ALERT PANIC SEVERE ERROR ERR ERRO FTL',
  warn: 'WARNING WARN WRN',
  info: 'NOTICE INFO INFORMATION INF',
  debug: 'DEBUG DBG DEBG DEBU',
  trace: 'TRACE TRC VERBOSE VRB SILLY FINE FINER FINEST',
};
const LEVELS = new Map(Object.entries(WORDS).flatMap(([level, all]) => all.split(' ').map((word) => [word, level as Level] as const)));
const ALL = [...LEVELS.keys()].sort((a, b) => b.length - a.length).join('|');
/** Written large, it is meant as a level and not as part of a sentence. */
const LARGE = new RegExp(`(?<![\\w-])(?:${ALL})(?![\\w-])`);
/** In small letters only in brackets, or first and with a colon. */
const SMALL = new RegExp(`\\[(?:\\w+:)?(${ALL})\\]|^[\\s\\]):|-]*\\[?(${ALL})\\]?(?=\\s*:|\\s+-)`, 'i');
const KEYED = new RegExp(`(?:"(?:level|severity|lvl|levelname|log\\.level|loglevel)"\\s*:\\s*"?|(?:^|\\s)(?:level|lvl|severity)="?)(${ALL}|[1-6]0(?!\\d))`, 'i');
const LETTERS: Readonly<Record<string, Level>> = { F: 'error', E: 'error', W: 'warn', I: 'info', D: 'debug', V: 'trace' };
/** Android: `1234  5678 W Tag:`, or `W/Tag(`. */
const LETTER = /^\s*(?:\d+\s+\d+\s+([VDIWEF])\s|([VDIWEF])\/[\w.]+)/;
/** What a web server answered. */
const ANSWERED = /"[A-Z]{3,8} [^"]*" ([45])\d{2} /;
const THROWN = /^(?:Exception in thread|Traceback \(most recent call last\)|panic: |Uncaught |Unhandled |thread '[^']*' panicked|(?:[a-z_]\w*\.)+[A-Z]\w*(?:Exception|Error)\b|[A-Z]\w*(?:Exception|Error): )/;

/** How bad a line is, if it says so. `after` is where the time ends. */
export function levelIn(text: string, after = 0): Said | undefined {
  const glog = after > 6 && /^[IWEF]\d{4} /.test(text) ? LETTERS[text[0] ?? ''] : undefined;
  if (glog) return { level: glog, from: 0, to: 1 };
  const keyed = text.includes('=') || /^\s*\{/.test(text) ? KEYED.exec(text.slice(0, 4000)) : null;
  if (keyed?.[1]) {
    const to = keyed.index + keyed[0].length;
    const number = Number(keyed[1]);
    const level = number ? (number >= 50 ? 'error' : number >= 40 ? 'warn' : number >= 30 ? 'info' : number >= 20 ? 'debug' : 'trace') : LEVELS.get(keyed[1].toUpperCase());
    return level && { level, from: to - keyed[1].length, to };
  }
  const rest = text.slice(after, after + 120);
  const large = LARGE.exec(rest);
  if (large) return { level: LEVELS.get(large[0]) ?? 'info', from: after + large.index, to: after + large.index + large[0].length };
  const small = SMALL.exec(rest);
  const word = small?.[1] ?? small?.[2];
  if (small && word) {
    const from = after + small.index + small[0].lastIndexOf(word);
    return { level: LEVELS.get(word.toUpperCase()) ?? 'info', from, to: from + word.length };
  }
  const letter = LETTER.exec(rest);
  const found = letter && (letter[1] ?? letter[2]);
  if (letter && found) {
    const from = after + letter.index + letter[0].lastIndexOf(found, letter[1] ? undefined : letter[0].indexOf('/'));
    return { level: LETTERS[found] ?? 'info', from, to: from + 1 };
  }
  const answered = ANSWERED.exec(text.slice(0, 4000));
  if (answered) return { level: answered[1] === '5' ? 'error' : 'warn' };
  return THROWN.test(rest.trimStart()) ? { level: 'error' } : undefined;
}

/** The rest of what the line before began: a step of a stack trace, or a line
 * that was moved in. */
export const goesOn = (text: string): boolean => /^(?:\s+\S|Caused by: |\.{3} \d+ more|Suppressed: |During handling of the above|The above exception was)/.test(text);
/** The last line of what Python throws stands at the edge again. */
export const endsTrace = (text: string): boolean => /^(?:\w+\.)*[A-Z]\w*(?:Error|Exception|Exit|Interrupt|Warning)\b/.test(text);

/** Whether a text is a log, whatever it is called: nearly every line begins with
 * a time, and most say how bad they are or go on in a program's way. */
export function isLog(text: string): boolean {
  const lines = text.split('\n').slice(0, 200).filter((line) => line.trim() !== '' && !goesOn(line));
  if (lines.length < 6) return false;
  const year = new Date().getUTCFullYear();
  let [timed, meant] = [0, 0];
  for (const line of lines) {
    const when = whenIn(line, year);
    if (when) timed += 1;
    if (when && (levelIn(line, when.to) || /^\]?\s*(?:\[|\S+\[\d+\]:|\S+ \S+\[\d+\]:)/.test(line.slice(when.to)))) meant += 1;
  }
  return timed >= lines.length * 0.9 && meant >= lines.length * 0.6;
}

/** Such as `4 min` or `0.3 s`: how long it was between two lines. */
export function took(ms: number): string {
  const long = Math.abs(ms);
  const round = (n: number) => String(Math.floor(n));
  if (long < 1) return `${long.toFixed(3).replace(/0+$/, '').replace(/\.$/, '')} ms`;
  if (long < 1000) return `${round(long)} ms`;
  if (long < 10_000) return `${(Math.floor(long / 100) / 10).toFixed(1).replace('.0', '')} s`;
  if (long < 60_000) return `${round(long / 1000)} s`;
  if (long < 3_600_000) return `${round(long / 60_000)} min`;
  if (long < 172_800_000) return `${round(long / 3_600_000)} h`;
  return `${round(long / 86_400_000)} days`;
}

/** How long it was from one time to the next, if both say the same much. A clock
 * without a day goes past midnight. */
export function between(a: When | undefined, b: When | undefined): number | undefined {
  if (!a || !b || a.lacks !== b.lacks || a.zoned !== b.zoned) return undefined;
  const ms = b.at - a.at;
  return a.lacks === 'day' && ms < -43_200_000 ? ms + 86_400_000 : ms;
}
