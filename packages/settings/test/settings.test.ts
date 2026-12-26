import assert from 'node:assert/strict';
import { test } from 'node:test';
import { make } from '../make.ts';
import { type Changed, type Format, formatOf, type New, Settings } from '../src/index.ts';

const settings = await Settings.of(make() as BufferSource);

const values = (text: string, format: Format) => {
  const found = settings.read(text, format);
  assert.equal(found.how, 'read');
  return found.how === 'read' ? found.values : [];
};
const applied = (text: string, it: Changed) => {
  assert.equal(it.how, 'fine', it.how === 'refused' ? it.why : '');
  return it.how === 'fine' ? [...it.puts].reverse().reduce((now, { from, to, insert }) => now.slice(0, from) + insert + now.slice(to), text) : text;
};
const text = (words: string): New => ({ kind: 'text', text: words });

test('places are letters as JavaScript counts them', () => {
  const file = '# 😀 é\n"kü": "a😀b" # c\nlist: [1, 2]\nend: no\n';
  const all = values(file, 'yaml');
  assert.deepEqual(all.map(({ key, what }) => [key, what]), [[0, 'group'], ['kü', 'text'], ['list', 'list'], [0, 'number'], [1, 'number'], ['end', 'bool']]);
  const [, first, list] = all;
  assert.equal(file.slice(first?.from, first?.to), '"a😀b"');
  assert.equal(file.slice(first?.at, first?.from), '"kü": ');
  assert.equal(first?.text, 'a😀b');
  assert.equal(list?.simple, true);
  assert.equal(list?.next, 5);
  assert.equal(applied(file, settings.set(file, 'yaml', 1, text('ü"😀'))), file.replace('a😀b', 'ü\\"😀'));
  assert.equal(applied(file, settings.set(file, 'yaml', 5, { kind: 'bool', on: true })), file.replace('no', 'yes'));
  assert.equal(applied(file, settings.add(file, 'yaml', 2, { kind: 'typed', text: '3' })), file.replace('2]', '2, 3]'));
  assert.equal(applied(file, settings.take(file, 'yaml', 3)), file.replace('1, ', ''));
});

test('what goes wrong is said in words', () => {
  assert.deepEqual(settings.read('{\n  "é": 1\n  "b": 2}', 'json'), { how: 'broken', broken: { at: 10, line: 2, why: 'a comma is missing after this' } });
  assert.deepEqual(settings.set('[1]', 'json', 1, { kind: 'written', text: 'x' }), { how: 'refused', why: 'This has to be a number.' });
  assert.equal(settings.set('[1]', 'json', 9, text('x')).how, 'refused');
  assert.equal(settings.read(`[${'1,'.repeat(100_001)}]`, 'json').how, 'large');
});

test('it goes on after the largest of files', () => {
  const large = JSON.stringify(Object.fromEntries(Array.from({ length: 20_000 }, (_, at) => [`key ${at}`, `value 😀 ${at}`])), null, 2);
  const start = performance.now();
  assert.equal(values(large, 'json').length, 20_001);
  assert.equal(applied(large, settings.set(large, 'json', 20_000, text('x'))), large.replace('value 😀 19999', 'x'));
  console.log(`20,000 values: read and changed in ${Math.round(performance.now() - start)} ms`);
  assert.equal(values('{"a": 1}', 'json').length, 2);
});

test('formats by name', () => {
  const all = { 'a.yml': 'yaml', 'A.YAML': 'yaml', 'tsconfig.jsonc': 'json', 'a.b.json': 'json', 'x.json5': 'json5', 'x.properties': 'properties', 'php.ini': 'ini', 'pom.xml': 'xml', 'Cargo.toml': 'toml' };
  for (const [name, format] of Object.entries(all)) assert.equal(formatOf(name), format, name);
  for (const name of ['.env', 'json', '.json', 'a.env', 'nginx.conf', 'a.ts']) assert.equal(formatOf(name), undefined, name);
});
