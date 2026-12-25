import assert from 'node:assert/strict';
import { test } from 'node:test';
import { ChangeSet, Text } from '@codemirror/state';
import { make } from '@node-black/settings/make';
import { type Format, Settings } from '@node-black/settings';
import { type Moves, SettingsFile, type Source } from '../src/settings/file.ts';
import { holdsOf, isDay, meant, openTo, rowsOf } from '../src/settings/rows.ts';
import { drawnAs, whatIs } from '../src/what.ts';

const reader = await Settings.of(make() as BufferSource);

/** A text that others change as well, with CodeMirror's own changes. */
class Page implements Source {
  text: string;
  writes = 0;
  locked = false;
  private readonly tells = new Set<(moves: Moves) => void>();
  constructor(text: string) { this.text = text; }
  type(from: number, to: number, insert: string) { this.apply([{ from, to, insert }]); }
  put = (puts: readonly { from: number; to: number; insert: string }[]) => {
    if (this.locked) return false;
    this.writes += 1;
    this.apply(puts);
    return true;
  };
  follow = (tell: (moves: Moves) => void) => { this.tells.add(tell); return () => this.tells.delete(tell); };
  private apply(puts: readonly { from: number; to: number; insert: string }[]) {
    const change = ChangeSet.of([...puts], this.text.length);
    this.text = change.apply(Text.of(this.text.split('\n'))).toString();
    for (const tell of this.tells) tell(change.desc);
  }
}
const opened = (text: string, format: Format = 'yaml') => {
  const page = new Page(text);
  const file = new SettingsFile(reader, format, page);
  file.start();
  return { page, file };
};
const rows = (file: SettingsFile, more: Partial<Parameters<typeof rowsOf>[0]> = {}) => rowsOf({ values: file.values, ids: file.ids, isOpen: () => true, find: '', can: true, ...more }).rows;
const idOf = (file: SettingsFile, name: string | number, value?: string) => {
  const row = rows(file).find((one) => one.name === name && (value === undefined || one.value === value));
  assert.ok(row, `no ${name}`);
  return row.id;
};

test('what somebody is changing stays the same thing while others type before it', () => {
  const { page, file } = opened('a: 1\nlist:\n  - x\n  - y\nb: two # note\n');
  const [b, y] = [idOf(file, 'b'), idOf(file, 2, 'y')];
  page.type(0, 0, '# hello\nnew: 0\n');
  page.type(page.text.indexOf('  - x'), page.text.indexOf('  - x'), '  - w\n');
  // Before it was read again.
  assert.equal(file.set(b, { kind: 'text', text: 'three' }), undefined);
  assert.equal(file.set(y, { kind: 'text', text: 'z' }), undefined);
  assert.equal(page.text, '# hello\nnew: 0\na: 1\nlist:\n  - w\n  - x\n  - z\nb: three # note\n');
  assert.equal(idOf(file, 'b'), b);
  assert.equal(idOf(file, 3), y);
  // Somebody types in the very same value.
  page.type(page.text.indexOf('three'), page.text.indexOf('three') + 5, 'four');
  file.look();
  assert.equal(idOf(file, 'b', 'four'), b);
});

test('looking, folding and a change to the same write nothing', () => {
  const { page, file } = opened('{"a": 1.0, "b": [1, 2]}', 'json');
  file.look();
  assert.equal(file.set(idOf(file, 'a'), { kind: 'written', text: '1.0' }), undefined);
  assert.equal(page.writes, 0);
});

test('lists grow and shrink, and every item keeps its name for the page', () => {
  const { page, file } = opened('{"b": ["x", "y"], "c": 1}', 'json');
  const [list, y, c] = [idOf(file, 'b'), idOf(file, 2, 'y'), idOf(file, 'c')];
  assert.equal(file.take(idOf(file, 1, 'x')), undefined);
  assert.equal(file.add(list, { kind: 'text', text: 'z' }), undefined);
  assert.equal(page.text, '{"b": ["y", "z"], "c": 1}');
  assert.deepEqual([idOf(file, 1), idOf(file, 'c'), idOf(file, 'b')], [y, c, list]);
  assert.equal(new Set(file.ids).size, file.ids.length);
});

test('while the code makes no sense nothing changes, and then it goes on', () => {
  const { page, file } = opened('{"a": 1, "b": 2}', 'json');
  const b = idOf(file, 'b');
  page.type(7, 8, '');
  assert.equal(file.set(b, { kind: 'written', text: '3' }), 'Line 1 of the code cannot be read right now.');
  assert.equal(file.wrong?.how, 'broken');
  assert.equal(file.values.length, 3);
  page.type(7, 7, ',');
  page.type(6, 7, '10');
  assert.equal(file.set(b, { kind: 'written', text: '3' }), undefined);
  assert.equal(page.text, '{"a": 10, "b": 3}');
  page.locked = true;
  assert.equal(file.set(b, { kind: 'written', text: '4' }), 'Nobody can write here right now.');
  page.locked = false;
  page.type(page.text.indexOf(', "b"'), page.text.length - 1, '');
  assert.equal(file.set(b, { kind: 'written', text: '4' }), 'Somebody took this out.');
});

test('at random, one types in the code and one changes values, and nothing is lost', () => {
  let seed = 7;
  const dice = (below: number) => { seed = (seed * 1_103_515_245 + 12_345) % 2_147_483_648; return Math.floor((seed / 2_147_483_648) * below); };
  for (let round = 0; round < 60; round++) {
    const { page, file } = opened(Array.from({ length: 12 }, (_, i) => `k${i}: v${i}  # n${i}\n`).join(''));
    const ids = Array.from({ length: 12 }, (_, i) => idOf(file, `k${i}`));
    const [said, notes] = [ids.map((_, i) => `v${i}`), ids.map((_, i) => `n${i}`)];
    for (let step = 0; step < 25; step++) {
      const at = dice(12);
      if (dice(2)) {
        // In the comment of a line, or a new line before it.
        const place = page.text.indexOf(`# ${notes[at]}\n`);
        if (dice(3)) { page.type(place + 2, place + 2, 'x'); notes[at] = `x${notes[at]}`; } else page.type(page.text.lastIndexOf('\n', place) + 1, page.text.lastIndexOf('\n', place) + 1, `# line ${step}\n`);
      } else {
        said[at] = `w${step} ${dice(100)}`;
        assert.equal(file.set(ids[at] ?? '', { kind: 'text', text: said[at] ?? '' }), undefined);
      }
    }
    const lines = page.text.split('\n').filter((line) => !line.startsWith('# line') && line);
    assert.deepEqual(lines, said.map((one, i) => `k${i}: ${one}  # ${notes[i]}`));
  }
});

test('each value gets what fits it', () => {
  const { file } = opened('n: 1.20\nt: words\nl: |\n  one\n  two\nb: Yes\nd: 2026-12-24\ntd: "2026-02-30"\nc: "#Ff8800"\nno: "#ff880"\ne:\nx: *y\n'.replace('n:', 'y: &y 1\nn:'));
  const all = Object.fromEntries(rows(file).map((row) => [row.name, row.holds]));
  assert.deepEqual(all, { y: 'number', n: 'number', t: 'text', l: 'long', b: 'bool', d: 'date', td: 'text', c: 'color', no: 'text', e: 'nothing', x: 'code' });
  const b = rows(file).find((row) => row.name === 'b');
  assert.deepEqual([b?.on, b?.value], [true, 'Yes']);
  assert.ok(isDay('2024-02-29') && !isDay('2026-02-29') && !isDay('2026-1-1'));
  assert.deepEqual(meant({ what: 'number', text: '1' }, '1.50'), { kind: 'written', text: '1.50' });
  assert.deepEqual(meant({ what: 'nothing', text: '' }, '5'), { kind: 'typed', text: '5' });
  // The line break at the end is not shown, and stays.
  const long = rows(file).find((row) => row.name === 'l');
  assert.equal(long?.value, 'one\ntwo');
  assert.deepEqual(meant({ what: 'text', text: 'one\ntwo\n' }, 'one'), { kind: 'text', text: 'one\n' });
  assert.equal(holdsOf({ what: 'text', text: 'x'.repeat(200) } as never), 'long');
});

test('sections: names, how many, and what is only a way to another', () => {
  const { file } = opened('[tool.poetry.group]\nx = 1\n[[bin]]\nname = "alma"\n[[bin]]\npath = "p"\npassword = "hunter2"\n', 'toml');
  assert.deepEqual(rows(file).map(({ name, aside, level, holds }) => [name, aside, level, holds]), [
    ['tool › poetry › group', undefined, 0, 'section'], ['x', undefined, 1, 'number'],
    ['bin', '2', 0, 'section'], ['alma', undefined, 1, 'section'], ['name', undefined, 2, 'text'], [2, undefined, 1, 'section'], ['path', undefined, 2, 'text'], ['password', undefined, 2, 'text'],
  ]);
  assert.deepEqual(rows(file, { isOpen: () => false }).map(({ name, aside }) => [name, aside]), [['tool › poetry › group', '1'], ['bin', '2']]);
  // Whoever only reads has no place to add something.
  const list = opened('a: [1]\n').file;
  assert.deepEqual([rows(list).length, rows(list, { can: false }).length], [3, 2]);
});

test('looking for something shows it with what it is in', () => {
  const { file } = opened('web:\n  port: 80\n  host: harbor\ndb:\n  user: harbor\n  size: 3\n');
  const found = rowsOf({ values: file.values, ids: file.ids, isOpen: () => false, find: 'HARBOR', can: true });
  assert.deepEqual([found.rows.map(({ name }) => name), found.found], [['web', 'host', 'db', 'user'], 2]);
  assert.deepEqual(rows(file, { find: 'web' }).map(({ name }) => name), ['web', 'port', 'host']);
  assert.deepEqual(rows(file, { find: 'nope' }), []);
});

test('a long file opens as deep as it is easy to look over', () => {
  const many = (sections: number, each: number) => opened(Array.from({ length: sections }, (_, i) => `s${i}:\n${Array.from({ length: each }, (__, k) => `  k${k}: 1\n`).join('')}`).join('')).file;
  assert.ok(openTo(many(3, 5).values) >= 2);
  assert.equal(openTo(many(100, 200).values), 1);
});

test('20,000 values are quick', () => {
  const { page, file } = opened(Array.from({ length: 1000 }, (_, i) => `s${i}:\n${Array.from({ length: 19 }, (__, k) => `  k${k}: value ${k}\n`).join('')}`).join(''));
  assert.equal(file.values.length, 20_001);
  const last = file.ids.at(-1) ?? '';
  const start = performance.now();
  page.type(0, 0, '# x\n');
  assert.equal(file.set(last, { kind: 'text', text: 'x' }), undefined);
  assert.equal(rows(file).length, 20_000);
  const took = performance.now() - start;
  console.log(`a change in 20,000 values: ${Math.round(took)} ms`);
  assert.ok(took < 1500, `${took} ms`);
});

test('which files', () => {
  assert.deepEqual(['a.json', 'a.YML', 'Cargo.toml', 'x.properties', 'php.ini', 'pom.xml'].map((name) => [drawnAs(name), whatIs(name)]), Array.from({ length: 6 }, () => ['settings', 'code']));
  assert.deepEqual(['.env', 'a.env', 'nginx.conf', 'main.rs', 'a.svg'].map(drawnAs), [undefined, undefined, undefined, undefined, undefined]);
});
