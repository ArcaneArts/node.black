// Random pages and random keys. Whatever happens, the words on the page change
// only by what the key does, and no mark turns into a word.
// Three files run it side by side. For a longer look, with other pages:
//   ROUNDS=5000 SEED=50 node --test 'test/anything-*.test.ts'

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { COMMANDS, type Command, link } from '../src/markdown/commands.ts';
import { dice } from './dice.ts';
import { Page } from './page.ts';

const BLOCKS = [
  'plain words here', 'some **bold** and *thin* text', '**all bold**', '`code` first', 'last `code`', '[a link](/to) goes', 'see [one][ref]', 'two\nlines', 'hard\\\nbreak', '# Title', '## Closed ##', 'Under\n===', 'Low\n---',
  '- one\n- two\n- three', '- one\n\n- two', '* a\n  * b\n    * c', '1. first\n2. second\n3. third', '1. same\n1. same', '- [ ] open\n- [x] done', '- item\n\n  second words', '- a\n  1. b\n  2. c\n- d',
  '> quoted\n> words', '> a\n>\n> b', '> - in\n> - side', '```js\nlet a = 1;\n\n  b();\n```', '    indented code', '---', '| a | b |\n| - | - |\n| c | d |', '<div>raw</div>', 'a \\* star', 'x &amp; y', '***both***', '_under_ score', 'text **"quoted"** word', '1) paren', '+ plus', '', '~~gone~~ here', '[^1]: a note', 'a[^1] b',
];

type Key = { name: string; press: (page: Page) => void; check: (before: string, after: string, page: Page) => boolean };
const command = (name: string, run: Command): Key => ({ name, press: (page) => page.do(run(page.state)), check: (a, b) => a === b });

/** Whether b is a without one stretch. */
const without = (a: string, b: string, most: number) => {
  if (b.length > a.length || a.length - b.length > most) return false;
  let start = 0;
  while (start < b.length && a[start] === b[start]) start++;
  return a.endsWith(b.slice(start));
};

const KEYS: Key[] = [
  { name: 'z', press: (page) => page.type('z'), check: (a, b) => b.length === a.length + 1 && without(b, a, 1) },
  { name: 'space', press: (page) => page.type(' '), check: (a, b) => a === b },
  { name: 'z z', press: (page) => page.type('z z'), check: (a, b) => b.length === a.length + 2 },
  { name: 'back', press: (page) => page.back(), check: (a, b) => without(a, b, 12) },
  { name: 'delete', press: (page) => page.delete(true), check: (a, b) => without(a, b, 12) },
  ...Object.entries(COMMANDS).filter(([name]) => name !== 'table').map(([name, run]) => command(name, run)),
  command('link', link('/x')),
];

/** Whether b is a with one stretch replaced by this. */
const replaced = (a: string, b: string, by: string) => {
  for (let at = 0; at + by.length <= b.length; at++) {
    if (b.startsWith(by, at) && a.startsWith(b.slice(0, at)) && a.endsWith(b.slice(at + by.length)) && b.length - by.length <= a.length) return true;
  }
  return false;
};

const REPLACES: Record<string, string> = { z: 'z', space: '', 'z z': 'zz', back: '', delete: '', enter: '', softBreak: '', rule: '' };
const ROUNDS = Number(process.env['ROUNDS'] ?? 170);
const SEED = Number(process.env['SEED'] ?? 1);

export const anything = (part: number) => test(`${ROUNDS} random pages with six random keys each, part ${part}`, () => {
  const roll = dice(SEED * 100 + part);
  const wrong = new Map<string, string>();
  let pressed = 0;
  for (let round = 0; round < ROUNDS; round++) {
    const text = `${Array.from({ length: 1 + roll(4) }, () => BLOCKS[roll(BLOCKS.length)] ?? '').join('\n\n')}${roll(3) === 0 ? '\n' : ''}\n\n[ref]: /z`;
    const page = new Page(text);
    let before = page.letters;
    for (let i = 0; i < 6; i++) {
      page.go(roll(page.text.length + 1));
      if (roll(4) === 0) {
        const { head } = page.state.selection.main;
        page.do({ selection: { anchor: head, head: Math.min(page.text.length, head + roll(20)) }, userEvent: 'select' });
      }
      const key = KEYS[roll(KEYS.length)];
      // HTML and link addresses are shown and edited as they are.
      if (!key || page.touches('raw')) continue;
      const over = !page.state.selection.main.empty && key.name in REPLACES;
      const { marked } = page;
      pressed += 1;
      let after = '';
      try {
        key.press(page);
        after = page.letters;
      } catch (e) {
        wrong.set(`${key.name} threw`, `${JSON.stringify(marked)}: ${e instanceof Error ? `${e.message} ${e.stack?.split('\n')[1] ?? ''}` : String(e)}`);
        break;
      }
      const rules = (words: string) => (key.name === 'rule' ? words.replaceAll(/---|\*\*\*/g, '') : words);
      const fine = over ? replaced(rules(before), rules(after), REPLACES[key.name] ?? '') : key.check(rules(before), rules(after), page);
      if (!fine) {
        const name = `${key.name}${over ? ' over a selection' : ''}`;
        const said = `${JSON.stringify(marked)}\n    became ${JSON.stringify(page.marked)}\n    ${before}\n    ${after}`;
        const old = wrong.get(name);
        if (!old || said.length < old.length) wrong.set(name, said);
        break;
      }
      before = after;
    }
  }
  assert.ok(pressed > ROUNDS * 3);
  assert.equal([...wrong].map(([name, said]) => `${name}: ${said}`).join('\n'), '');
});
