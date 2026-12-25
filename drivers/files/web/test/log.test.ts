import assert from 'node:assert/strict';
import { test } from 'node:test';
import { lineOf, linesIn, plain, rowsOf, widthOf } from '../src/log/lines.ts';
import { Log } from '../src/log/log.ts';
import { between, isLog, levelIn, took, whenIn } from '../src/log/said.ts';
import { HIGH } from '../src/log/sight.ts';
import type { Source } from '../src/log/source.ts';
import { whatIs, writtenAs } from '../src/what.ts';

const bytes = (text: string) => new TextEncoder().encode(text);
const iso = (at: number | undefined) => (at === undefined ? undefined : new Date(at).toISOString());

test('logs are known by their name, also when they were put aside or packed', () => {
  assert.deepEqual(['app.log', 'APP.LOG', 'app.log.1', 'app.log.2026-12-24', 'app.log-20261224', 'app.log.gz', 'app.log.3.gz', 'syslog', 'syslog.2.gz', 'error_log', 'nohup.out'].map(whatIs), Array(11).fill('log'));
  assert.deepEqual(['blog', 'logs', 'app.logic', 'a.log.zip', 'notes.gz', 'catalog', 'changelog.md', 'changelog'].map(whatIs), ['other', 'other', 'other', 'archive', 'archive', 'other', 'page', 'other']);
  assert.deepEqual(['a.log', 'a.log.gz'].map(writtenAs), ['plain', undefined]);
});

/** Lines as real programs write them, when each was written, and how bad it is. */
const REAL: readonly [line: string, when: string | undefined, level: string | undefined][] = [
  ['2026-12-25T14:03:01.123Z INFO  server started on port 4793', '2026-12-25T14:03:01.123Z', 'info'],
  ['2026-12-25 14:03:01,123 [main] ERROR com.tide.Harbor - it broke', '2026-12-25T14:03:01.123Z', 'error'],
  ['2026-12-25 14:03:01.123+01:00 WARN slow', '2026-12-25T13:03:01.123Z', 'warn'],
  ['[2026-12-25 14:03:01] production.DEBUG: query took 3 ms', '2026-12-25T14:03:01.000Z', 'debug'],
  ['2026/12/25 14:03:01 [error] 31#31: *1 open() "/x" failed (2: No such file)', '2026-12-25T14:03:01.000Z', 'error'],
  ['[Fri Dec 25 14:03:01.123456 2026] [core:warn] [pid 35708] AH00098: pid file', '2026-12-25T14:03:01.123Z', 'warn'],
  ['203.0.113.9 - dana [25/Dec/2026:14:03:01 +0000] "GET /tides HTTP/1.1" 200 512 "-" "curl"', '2026-12-25T14:03:01.000Z', undefined],
  ['203.0.113.9 - - [25/Dec/2026:15:03:01 +0100] "GET /x HTTP/1.1" 502 0 "-" "-"', '2026-12-25T14:03:01.000Z', 'error'],
  ['203.0.113.9 - - [25/Dec/2026:14:03:01 +0000] "GET /x HTTP/1.1" 404 0 "-" "-"', '2026-12-25T14:03:01.000Z', 'warn'],
  ['Dec 25 14:03:01 harbor sshd[812]: Accepted publickey for dana', '2026-12-25T14:03:01.000Z', undefined],
  ['Dec  5 14:03:01 harbor kernel: usb 1-1: new device', '2026-12-05T14:03:01.000Z', undefined],
  ['<34>1 2026-12-25T14:03:01.003Z harbor su - ID47 - failed', '2026-12-25T14:03:01.003Z', undefined],
  ['E1225 14:03:01.123456    1234 server.go:42] cannot listen', '2026-12-25T14:03:01.123Z', 'error'],
  ['12-25 14:03:01.123  1234  5678 W Tides: no signal', '2026-12-25T14:03:01.123Z', 'warn'],
  ['web-1  | 2026-12-25T14:03:01Z trace waiting', '2026-12-25T14:03:01.000Z', undefined],
  ['{"level":50,"time":1798207381123,"msg":"it broke"}', '2026-12-25T14:03:01.123Z', 'error'],
  ['{"timestamp":"2026-12-25T14:03:01Z","severity":"WARNING","message":"slow"}', '2026-12-25T14:03:01.000Z', 'warn'],
  ['time="2026-12-25T14:03:01Z" level=info msg="no errors"', '2026-12-25T14:03:01.000Z', 'info'],
  ['ts=1798207381.5 level=debug msg=tick', '2026-12-25T14:03:01.500Z', 'debug'],
  ['12/25/2026 2:03:01 PM  Information  Service started', '2026-12-25T14:03:01.000Z', undefined],
  ['25.12.2026 14:03:01 FEHLER nichts geht', '2026-12-25T14:03:01.000Z', undefined],
  ['[25Dec2026 14:03:01.123] [main/INFO] [tide/]: loading', '2026-12-25T14:03:01.123Z', 'info'],
  ['2026-12-25 14:03:01.123 UTC [81] LOG:  checkpoint starting: time', '2026-12-25T14:03:01.123Z', undefined],
  ['2026-12-25 14:03:01.123 UTC [81] FATAL:  the database is starting up', '2026-12-25T14:03:01.123Z', 'error'],
  ['error: Uncaught exception', undefined, 'error'],
  ['npm ERR! code ELIFECYCLE', undefined, 'error'],
  ['Exception in thread "main" java.lang.IllegalStateException: no tide', undefined, 'error'],
  ['Traceback (most recent call last):', undefined, 'error'],
  // Nothing here is certain.
  ['0 errors, 0 warnings', undefined, undefined],
  ['Ask for information about the error handling', undefined, undefined],
  ['Backup of 2026-12-24 10:00:00 done', undefined, undefined],
  ['20261225140301 is an order number', undefined, undefined],
  ['1798207381123 is a phone number', undefined, undefined],
  ['10.0.14.03:01:02 is nothing', undefined, undefined],
];

test('the time and the level of a line are found as real programs write them', () => {
  for (const [line, when, level] of REAL) {
    const found = whenIn(line, 2026);
    assert.deepEqual([iso(found?.at), levelIn(line, found?.to)?.level], [when, level], line);
    const said = levelIn(line, found?.to);
    if (said?.from !== undefined) assert.match(line.slice(said.from, said.to), /^\w+$/, line);
  }
  const clock = whenIn('[14:03:01] [Server thread/WARN]: Can\'t keep up!', 2026);
  assert.deepEqual([clock?.lacks, clock?.at, levelIn('[14:03:01] [Server thread/WARN]: Can\'t', clock?.to)?.level], ['day', 50_581_000, 'warn']);
  const since = whenIn('[12345.678901] usb 1-1: new device', 2026);
  assert.deepEqual([since?.lacks, since?.at], ['start', 12_345_678.901]);
});

test('how long it was between two lines is only said if both know the same', () => {
  const at = (text: string) => whenIn(text, 2026);
  assert.equal(between(at('23:59:58 a'), at('00:00:03 b')), 5000);
  assert.equal(between(at('2026-12-25T14:03:01Z a'), at('2026-12-25T15:03:02+01:00 b')), 1000);
  assert.equal(between(at('2026-12-25T14:03:01Z a'), at('14:03:02 b')), undefined);
  assert.deepEqual([0.25, 40, 1500, 12_345, 90_000, 7_300_000, 200_000_000].map(took), ['0.25 ms', '40 ms', '1.5 s', '12 s', '1 min', '2 h', '2 days']);
});

const rows = (text: string, open?: boolean) => rowsOf(linesIn(bytes(text), 0, 2026), () => open ?? false);
const shown = (text: string, open?: boolean) => rows(text, open).map((row) => (row.fold ? `${row.fold.times}× ` : '') + row.line.text);

test('lines that are the same are one, and only if that is certain', () => {
  assert.deepEqual(shown('a\nb\nb\nb\nc\n'), ['a', '3× b', 'c']);
  assert.deepEqual(shown('a\nb\nb\nb\nc\n', true), ['a', '3× b', 'b', 'b', 'c']);
  // Only the time is another.
  const timed = '2026-12-25 14:03:01 WARN slow\n2026-12-25 14:03:02 WARN slow\n2026-12-25 14:03:09.5 WARN slow\n';
  assert.deepEqual(shown(timed), ['3× 2026-12-25 14:03:01 WARN slow']);
  // One other letter, however small, is another line. So is a time that is not
  // when the line was written.
  assert.equal(rows('14:03:01 took 3 ms\n14:03:02 took 4 ms\n').length, 2);
  assert.equal(rows('restored 2026-12-24 10:00:00\nrestored 2026-12-23 10:00:00\n').length, 2);
  assert.equal(rows('1798207381123 done\n1798207381124 done\n').length, 2);
  assert.equal(rows('2026-12-25 14:03:01 a\n2026-12-25T14:03:02Z a\n').length, 1);
  assert.equal(rows('\n\n\n').length, 3);
  // A line that is cut may go on differently.
  const long = 'x'.repeat(5000);
  assert.equal(rows(`${long}1\n${long}2\n`).length, 2);
});

test('a stack trace stays with its line, is as bad as it, and is folded with it', () => {
  const java = (time: string, line = 12) => `${time} ERROR it broke\njava.lang.IllegalStateException: no tide\n\tat com.tide.Harbor.open(Harbor.java:${line})\n\t... 23 more\nCaused by: java.io.IOException: gone\n\tat com.tide.Net.read(Net.java:7)\n`;
  const [first, thrown, step] = rows(java('14:03:01'));
  assert.deepEqual([first?.level, thrown?.level, step?.level, step?.line.goes], ['error', 'error', 'error', true]);
  const python = (time: string) => `${time} ERROR no answer\n  File "a.py", line 3, in <module>\nValueError: no tide\n`;
  assert.deepEqual(shown(python('14:03:01') + python('14:03:05') + '14:03:06 INFO on\n'), ['2× 14:03:01 ERROR no answer', '  File "a.py", line 3, in <module>', 'ValueError: no tide', '14:03:06 INFO on']);
  // Another step means another trace.
  const other = python('14:03:05').replace('line 3', 'line 4');
  assert.equal(rows(python('14:03:01') + other).filter((row) => row.fold).length, 0);
});

test('what a terminal would color or move is shown as letters of one width', () => {
  assert.equal(plain('\x1b[1;31mERR\x1b[0mOR\r'), 'ERROR');
  assert.equal(plain('a\tbc\td'), 'a   bc  d');
  assert.equal(plain('10%\r20%\x07'), '10%·20%·');
  assert.deepEqual([widthOf('abc'), widthOf('潮汐'), widthOf('🌊')], [3, 4, 2]);
  const line = lineOf(bytes('é'.repeat(9000)), 5, 18_006, 2026);
  assert.deepEqual([line.text.length, line.cut, line.end], [4000, true, 18_006]);
});

test('a text is a log only if nearly every line says so', () => {
  const lines = (n: number, each: (i: number) => string) => Array.from({ length: n }, (_, i) => each(i)).join('\n');
  assert.ok(isLog(lines(20, (i) => `2026-12-25 14:03:${10 + i} INFO tide ${i}`)));
  assert.ok(isLog(lines(20, (i) => `Dec 25 14:03:${10 + i} harbor sshd[${i}]: hello`)));
  assert.ok(!isLog(lines(3, (i) => `2026-12-25 14:03:${10 + i} INFO tide ${i}`)));
  assert.ok(!isLog(lines(20, (i) => `2026-12-${10 + i} 14:00:00 Walked to the harbor with Lee`)));
  assert.ok(!isLog(lines(20, (i) => `INFO about the boat, part ${i}`)));
});

/** A file in memory, and what was asked of it. */
function file(text: string, id = '1', packed = false) {
  const all = bytes(text);
  const asked = { read: 0, bytes: 0, finds: 0, most: 0 };
  let known = packed ? 0 : all.length;
  const source: Source = {
    id, size: packed ? null : all.length,
    async about() {
      known = Math.min(all.length, known + 200_000);
      return { bytes: known, done: known === all.length, packed: { read: known, of: all.length }, wrong: null };
    },
    async read(from, to) {
      assert.ok(from >= 0 && to <= known, `asked for ${from} to ${to} of ${known}`);
      asked.read += 1;
      asked.bytes += to - from;
      asked.most = Math.max(asked.most, to - from);
      return all.slice(from, to);
    },
    async find(from, to, words, exact) {
      asked.finds += 1;
      // As the server does it: a few at a time.
      const hits: number[] = [];
      for (let at = 0; at < all.length;) {
        const next = all.indexOf(10, at) + 1 || all.length;
        const line = new TextDecoder().decode(all.subarray(at, next));
        const hit = exact ? line.indexOf(words) : line.toLowerCase().indexOf(words.toLowerCase());
        if (hit >= 0 && at >= from && at < to) hits.push(at + hit);
        at = next;
        if (hits.length === 500) return { hits, looked: Math.min(at, to) };
      }
      return { hits, looked: to };
    },
  };
  return { source, asked };
}
const settled = async (log: Log) => {
  for (let i = 0, seen = -1; i < 200 && seen !== log.seen; i++) {
    seen = log.seen;
    await new Promise((resolve) => setTimeout(resolve, 5));
  }
};
const opened = async (source: Source, high = 600, letters = 0) => {
  const log = new Log(source, { year: 2026 });
  log.fit(high, letters);
  await log.open();
  await settled(log);
  return log;
};
/** The lines somebody would see. */
const seen = (log: Log) => {
  const { sight } = log;
  const out: string[] = [];
  for (let row = sight.rowAt(sight.scrolled + 1); row < sight.rows.length && sight.topOf(row) < sight.scrolled + sight.high - 1; row++) out.push(sight.rows[row]?.line.text ?? '');
  return out;
};
const line = (i: number) => `2026-12-25 ${String(10 + Math.floor(i / 3600)).padStart(2, '0')}:${String(Math.floor(i / 60) % 60).padStart(2, '0')}:${String(i % 60).padStart(2, '0')} INFO tide ${i}`;
const long = (n: number) => Array.from({ length: n }, (_, i) => `${line(i)}\n`).join('');
const numbers = (log: Log) => seen(log).map((text) => Number(/\d+$/.exec(text)?.[0]));

test('a long log opens at its end, and only what is near is asked for', async () => {
  const { source, asked } = file(long(40_000));
  const log = await opened(source);
  assert.equal(numbers(log).at(-1), 39_999);
  assert.ok(log.sight.atEnd && log.follows);
  assert.ok(asked.bytes < 500_000, `${asked.bytes} bytes`);
});

test('scrolling up goes through every line, and nothing in sight moves', async () => {
  const log = await opened(file(long(20_000)).source);
  let last = numbers(log)[0] ?? 0;
  for (let i = 0; i < 900 && last > 0; i++) {
    log.scroll(Math.max(0, log.sight.scrolled - 560));
    const before = numbers(log);
    await new Promise((resolve) => setTimeout(resolve));
    const now = numbers(log);
    // What arrives above does not push what somebody reads.
    if (before.length > 5) assert.equal(now[0], before[0]);
    assert.ok(now.length === 0 || (now.at(-1) ?? 0) >= last - 1, `${last} is followed by ${now.at(-1)}`);
    if (now.length > 0) last = now[0] ?? last;
    if (now.length === 0) await settled(log);
  }
  assert.equal(last, 0);
  assert.ok(!log.follows);
  assert.equal(log.sight.rows[0]?.line.at, 0);
});

test('any place can be gone to at once, and the ends are where they should be', async () => {
  const { source, asked } = file(long(60_000));
  const log = await opened(source);
  const before = asked.bytes;
  log.scroll(log.sight.all / 2);
  await settled(log);
  const middle = numbers(log)[10] ?? 0;
  assert.ok(middle > 25_000 && middle < 35_000, `${middle}`);
  assert.ok(asked.bytes - before < 600_000);
  log.toStart();
  await settled(log);
  assert.deepEqual([numbers(log)[0], log.sight.top, log.sight.scrolled], [0, 0, 0]);
  log.toEnd();
  await settled(log);
  assert.equal(numbers(log).at(-1), 59_999);
  assert.ok(!log.follows, 'going to the end is not following it');
});

test('it follows while the file grows, and stops when somebody scrolls up', async () => {
  const log = await opened(file(long(5000)).source);
  await log.update(file(`${long(5000)}${line(5000)}\nhalf a li`, '2').source);
  await settled(log);
  assert.deepEqual(seen(log).slice(-2), [line(5000), 'half a li']);
  await log.update(file(`${long(5000)}${line(5000)}\nhalf a line\n`, '3').source);
  await settled(log);
  assert.deepEqual(seen(log).slice(-2), [line(5000), 'half a line']);
  assert.equal(log.changed, null);

  log.scroll(log.sight.scrolled - 300);
  await settled(log);
  assert.ok(!log.follows);
  const top = seen(log)[0];
  await log.update(file(`${long(5000)}${line(5000)}\nhalf a line\n${long(300)}`, '4').source);
  await settled(log);
  assert.equal(seen(log)[0], top);
  log.follow(true);
  await settled(log);
  assert.equal(numbers(log).at(-1), 299);
});

test('it says when the file was replaced or cut', async () => {
  const log = await opened(file(long(5000)).source);
  await log.update(file(`a new day\n${long(6000)}`, '2').source);
  await settled(log);
  assert.deepEqual(log.changed, { what: 'replaced', waits: false });
  assert.equal(numbers(log).at(-1), 5999);
  await log.update(file(`a new day\n${long(10)}`, '3').source);
  await settled(log);
  assert.deepEqual(log.changed, { what: 'cut', waits: false });
  assert.equal(log.sight.size, bytes(`a new day\n${long(10)}`).length);

  // Whoever reads further up goes on with what they had.
  const reads = await opened(file(long(5000)).source);
  reads.scroll(reads.sight.scrolled - 900);
  await settled(reads);
  const before = seen(reads);
  await reads.update(file('nothing\n', '2').source);
  await settled(reads);
  assert.deepEqual([reads.changed, seen(reads)], [{ what: 'replaced', waits: true }, before]);
  reads.showNew();
  await settled(reads);
  assert.deepEqual(seen(reads), ['nothing']);
});

test('a packed log shows its end while it is still unpacked', async () => {
  const { source } = file(long(20_000), '1', true);
  const log = new Log(source, { year: 2026 });
  log.fit(600, 0);
  const ends: number[] = [];
  log.subscribe(() => {
    const at = numbers(log).at(-1);
    if (at !== undefined && log.sight.atEnd && ends.at(-1) !== at) ends.push(at);
  });
  await log.open();
  await settled(log);
  assert.equal(ends.at(-1), 19_999);
  assert.ok(log.about?.done);
});

test('every line with the words is found, also one that is folded or far away', async () => {
  const text = `${long(30_000)}${'the same tide\n'.repeat(50)}${long(5)}`;
  const log = await opened(file(text).source);
  log.search('TIDE 1234');
  await settled(log);
  const expected = Array.from({ length: 30_000 }, (_, i) => i).filter((i) => String(i).startsWith('1234')).length;
  assert.deepEqual([log.looking?.hits.length, log.looking?.done], [expected, 1]);
  assert.ok(seen(log).some((one) => one.endsWith('tide 12349')), 'the last one is in sight');
  log.step(1);
  await settled(log);
  assert.ok(seen(log).some((one) => one.endsWith('tide 1234')), 'around to the first');

  log.search('the same');
  await settled(log);
  assert.equal(log.looking?.hits.length, 50);
  const folds = () => log.sight.rows.filter((row) => row.fold).map((row) => [row.fold?.times, row.fold?.open]);
  // The first of fifty stands for all of them. The next is folded away, so they
  // are unfolded to get to it.
  assert.deepEqual(folds(), [[50, false]]);
  log.step(1);
  await settled(log);
  assert.deepEqual([folds(), log.looking?.at], [[[50, true]], 1]);
  log.search('same tide', true);
  await settled(log);
  assert.equal(log.looking?.hits.length, 50);
  log.search('SAME', true);
  await settled(log);
  assert.deepEqual([log.looking?.hits.length, log.looking?.done], [0, 1]);
  // What is new is looked through as well, and nothing is counted twice.
  log.search('tide 29999');
  await settled(log);
  assert.equal(log.looking?.hits.length, 1);
  await log.update(file(`${text}tide 29999 again\n`, '2').source);
  await settled(log);
  assert.equal(log.looking?.hits.length, 2);
});

test('a time is found in a few steps', async () => {
  const { source, asked } = file(long(40_000));
  const log = await opened(source);
  const before = asked.bytes;
  const at = Date.UTC(2026, 11, 25, 13, 0, 0);
  assert.ok(await log.goToTime(() => at));
  await settled(log);
  assert.equal(log.sight.rows.find((row) => row.line.at === log.chosen)?.line.text, line(10_800));
  assert.ok(asked.bytes - before < 900_000, `${asked.bytes - before} bytes`);
  // Before everything and after everything.
  assert.ok(await log.goToTime(() => 0));
  assert.equal(log.chosen, 0);
  assert.ok(await log.goToTime(() => Date.UTC(2030, 0, 1)));
  await settled(log);
  assert.equal(numbers(log).at(-1), 39_999);
  assert.ok(!(await (await opened(file('no\ntime\n').source)).goToTime(() => at)));
});

test('a line longer than a window is cut, and shown when somebody wants it', async () => {
  const text = `${long(100)}${'x'.repeat(700_000)}needle\n${long(3)}`;
  const log = await opened(file(text).source, 600, 80);
  const row = log.sight.rows.find((one) => one.line.cut);
  assert.equal(row?.line.text.length, 4000);
  assert.ok(row);
  await log.whole(row.line);
  const more = log.sight.rows.find((one) => one.line.at === row.line.at);
  assert.equal(more?.line.text.length, 32_000);
  assert.equal(log.sight.topOf(log.sight.rows.indexOf(more!) + 1) - log.sight.topOf(log.sight.rows.indexOf(more!)), Math.ceil(32_008 / 80) * HIGH);
});

test('wrapping keeps the line at the top where it is', async () => {
  const log = await opened(file(long(5000)).source);
  log.scroll(log.sight.scrolled - 5000);
  await settled(log);
  const top = seen(log)[0];
  log.fit(600, 20);
  await settled(log);
  assert.equal(seen(log)[0], top);
  log.fit(600, 0);
  await settled(log);
  assert.equal(seen(log)[0], top);
});
