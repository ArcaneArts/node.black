import assert from 'node:assert/strict';
import { test } from 'node:test';
import { asFile, variablesIn, withName, withNew, without, withValue, wrongName } from '../src/env.ts';
import { whatIs } from '../src/what.ts';

const FILE = `# The harbor
export HOST=harbor.example.org   # where it runs

PORT = 4747
KEY="a \\"b\\" c\\nnext"
PLAIN='C:\\new $HOME #1'
LONG="-----BEGIN-----
abc
-----END-----"
EMPTY=
YAML: yes
not a variable
  INDENTED=1
PORT=5000
`;
const named = (text: string) => Object.fromEntries(variablesIn(text).map((one) => [one.id, one.value]));

test('a name says that a file has variables in it', () => {
  assert.deepEqual(['.env', '.env.local', '.ENV.production.local', 'prod.env', '.env.example'].map(whatIs), ['env', 'env', 'env', 'env', 'env']);
  assert.deepEqual(['env', '.env.ts', '.envrc', 'env.md', '.environment'].map(whatIs), ['other', 'code', 'other', 'page', 'other']);
});

test('variables are read the way most programs read them', () => {
  assert.deepEqual(named(FILE), {
    'HOST#1': 'harbor.example.org', 'PORT#1': '4747', 'KEY#1': 'a "b" c\nnext', 'PLAIN#1': 'C:\\new $HOME #1',
    'LONG#1': '-----BEGIN-----\nabc\n-----END-----', 'EMPTY#1': '', 'YAML#1': 'yes', 'INDENTED#1': '1', 'PORT#2': '5000',
  });
  assert.deepEqual(variablesIn(FILE).filter((one) => one.over).map((one) => one.id), ['PORT#1']);
  // A quote that nothing closes does not take the lines after it.
  assert.deepEqual(named('A="open\nB=2\nC="x"\n'), { 'A#1': '"open', 'B#1': '2', 'C#1': 'x' });
  assert.deepEqual(named("A='C:\\'\nB='x'\n"), { 'A#1': 'C:\\', 'B#1': 'x' });
  assert.deepEqual(named('A=a#b\nB=a #b\nC=#b\nD="x" # y\nE="a" b\n'), { 'A#1': 'a#b', 'B#1': 'a', 'C#1': '', 'D#1': 'x', 'E#1': '"a" b' });
  assert.deepEqual([named(''), named('\uFEFF'), named('\n\n#\n')], [{}, {}, {}]);
  assert.deepEqual(named('\uFEFFA=1'), { 'A#1': '1' });
});

test('a change leaves everything else alone, to the last space', () => {
  const change = (id: string, value: string) => withValue(FILE, id, value);
  assert.equal(change('HOST#1', 'sea.example.org'), FILE.replace('harbor.example.org', 'sea.example.org'));
  assert.equal(change('PORT#1', '1'), FILE.replace('PORT = 4747', 'PORT = 1'));
  assert.equal(change('PORT#2', '1'), FILE.replace('PORT=5000', 'PORT=1'));
  assert.equal(change('EMPTY#1', 'two words'), FILE.replace('EMPTY=', "EMPTY='two words'"));
  assert.equal(change('PLAIN#1', 'x'), FILE.replace("'C:\\new $HOME #1'", "'x'"));
  assert.equal(change('LONG#1', 'a\nb'), FILE.replace(/"-----BEGIN[^"]*"/, '"a\nb"'));
  // A line break stays the sign it was.
  assert.equal(change('KEY#1', 'a\nb'), FILE.replace(/KEY=.*/, 'KEY="a\\nb"'));
  assert.equal(change('HOST#1', 'harbor.example.org'), FILE);
  assert.equal(change('NOBODY#1', 'x'), FILE);
  assert.equal(withName(FILE, 'HOST#1', 'SERVER'), FILE.replace('HOST', 'SERVER'));
  assert.equal(withName('export export=1', 'export#1', 'A'), 'export A=1');
  assert.equal(without(FILE, new Set(['LONG#1', 'PORT#1'])), FILE.replace(/LONG=[^"]*"[^"]*"\n/, '').replace('PORT = 4747\n', ''));
});

test('new lines end the way the others do', () => {
  assert.equal(withNew('A=1\r\nB=2', 'C', '3'), 'A=1\r\nB=2\r\nC=3\r\n');
  assert.equal(withNew('', 'C', 'x\ny'), "C='x\ny'\n");
  assert.equal(withNew('A=1\r\n', 'C', 'x\ny'), "A=1\r\nC='x\r\ny'\r\n");
  assert.equal(withValue("A='x'\r\nB=1\r\n", 'A#1', 'x\ny'), "A='x\r\ny'\r\nB=1\r\n");
  assert.equal(asFile([{ name: 'A', value: '1' }, { name: 'B', value: "it's $5" }]), 'A=1\nB="it\'s \\$5"\n');
});

/** Always the same numbers, so that whatever fails fails again. */
function dice(seed: number): (sides: number) => number {
  let state = seed;
  return (sides) => {
    state = (Math.imul(state, 1_103_515_245) + 12_345) >>> 0;
    return (state >>> 8) % sides;
  };
}

test('whatever somebody types is read back, and nothing else moves', () => {
  const roll = dice(7);
  const pick = <T>(all: readonly T[]): T => all[roll(all.length)] as T;
  const signs = ['a', 'B', '7', ' ', '\t', '"', "'", '`', '\\', '$', '#', '=', ':', '\n', 'n', '&', 'ü', '{', '-', '\\n', '\\"', "\\'"];
  const anything = () => Array.from({ length: roll(9) }, () => pick(signs)).join('');
  for (let round = 0; round < 20_000; round++) {
    const end = pick(['\n', '\r\n']);
    const others = ['# note', '', 'export A=1', 'B="two words"', "C='it is'  # why", 'D=`x`', 'E="1\\n2"', `F="1${end}2"`, 'junk here', 'G: 4', 'H=']
      .filter(() => roll(2) === 0);
    const text = others.join(end) + pick(['', end]);
    const before = variablesIn(text);
    const value = anything();
    const one = before.length > 0 && roll(3) > 0 ? pick(before) : undefined;
    const after = one ? withValue(text, one.id, value) : withNew(text, 'NEW', value);
    const why = `${JSON.stringify(text)} ${one?.id ?? 'NEW'} = ${JSON.stringify(value)} gave ${JSON.stringify(after)}`;
    const id = one?.id ?? 'NEW#1';
    assert.equal(named(after)[id], value, why);
    // Every other one is what it was, and so is every line that has none.
    assert.deepEqual(variablesIn(after).filter((it) => it.id !== id), before.filter((it) => it.id !== id), why);
    const last = one ? value : '';
    assert.equal(one ? withValue(after, id, last) : without(after, new Set([id])), one ? after : (text === '' || text.endsWith('\n') ? text : text + (text.includes('\r') ? '\r\n' : '\n')), why);
    if (one) assert.equal(without(after, new Set([id])), without(text, new Set([id])), why);
  }
});

test('a name that no program would take is refused', () => {
  assert.deepEqual(['A_b.c-1', '', 'A B', 'A=B', 'Ä'].map((name) => wrongName(name) === undefined), [true, false, false, false, false]);
});
