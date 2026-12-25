import assert from 'node:assert/strict';
import { test } from 'node:test';
import { NAMES } from '../src/kit/parts.ts';
import { readApp } from '../src/kit/read.ts';

const HELLO = 'export default function App() { return <Text>Hello</Text>; }';

/** Runs what came out, with components that only say how they were used. */
function drawn(text: string): unknown {
  const h = (tag: unknown, props: object | null, ...children: unknown[]) => ({ tag, ...props, ...(children.length > 0 && { children }) });
  const app = new Function('$h', ...NAMES, readApp(text).code)(h, ...NAMES) as () => unknown;
  return app();
}

test('JSX becomes calls', () => {
  assert.deepEqual(drawn(HELLO), { tag: 'Text', children: ['Hello'] });
  assert.deepEqual(drawn(`const Row = 'Row';
    export default () => (
      <Section title="A &amp; B" quiet {...{ x: 1 }}>
        Two
        lines
        {/* nothing */}
        {[1, 2].map((n) => <Row key={n} on={<Strong>{n}</Strong>} />)}
        <>a{' '}b</>
      </Section>
    );`), {
    tag: 'Section', title: 'A & B', quiet: true, x: 1,
    children: ['Two lines', [1, 2].map((n) => ({ tag: 'Row', key: n, on: { tag: 'Strong', children: [n] } })), { tag: 'Fragment', children: ['a', ' ', 'b'] }],
  });
});

test('a line of code stays on its line', () => {
  const { code } = readApp(`// one\nimport { Text } from 'x';\n\nexport default function App() {\n  return (\n    <Section\n      title="A"\n    >\n      <Text>\n        {oops()}\n      </Text>\n    </Section>\n  );\n}\nconst last = 1;`);
  const line = (what: string) => code.split('\n').findIndex((one) => one.includes(what)) + 1;
  assert.deepEqual([line('oops()'), line('const last')], [10, 15]);
});

test('imports out of habit do no harm', () => {
  assert.deepEqual(drawn(`import React, { useState as state } from 'react';\nimport { Text } from '@node-black/ui';\nexport default () => <Text>{typeof state}{state}</Text>;`), { tag: 'Text', children: ['string', 'useState'] });
});

test('the places are read and never run', () => {
  const uses = (text: string) => readApp(`export const uses = ${text};\n${HELLO}`).uses;
  assert.deepEqual(uses("{ boats: { at: '/workshop/Boats', may: 'write' }, 'days': { at: `node:k29x` } }"), [{ name: 'boats', at: '/workshop/Boats', may: 'write' }, { name: 'days', at: 'node:k29x', may: 'read' }]);
  assert.deepEqual(uses("{ __proto__: { at: '/a' } }").map((one) => one.name), ['__proto__']);
  for (const wrong of ["{ a: { at: '/' + name } }", '{ ...more }', "{ a: { at: '/' } }", "{ a: { at: 'https://evil.example' } }", "{ a: { at: 'node:k29x#event/1' } }", "{ a: { at: '/a', may: 'admin' } }", "{ a: { at: '/a', why: 'x' } }", "{ get a() { return 1; } }", "{ ['a']: { at: '/a' } }", "'all'", "{ 'a b': { at: '/a' } }"]) {
    assert.throws(() => uses(wrong), /^Error: Line 1: /, wrong);
  }
});

test('a mistake says where it is and what to do', () => {
  for (const [text, says] of [
    ['export default () => <div />;', /Line 1: There is no <div>\. Use Section/],
    ['export default () => (\n<Button />);', /Line 2: There is no <Button>\. Use Act/],
    ['export default () => <Nope />;', /There is no <Nope>\. There are Headline, Text/],
    ['export default () => <a.b />;', /without a dot/],
    ["import { Chart } from 'chart.js';\nexport default () => null;", /Line 1: There is no Chart/],
    ["import chart from 'chart.js';\nexport default () => null;", /nothing to import/],
    ["export default () => import('https://evil.example/x.js');", /Nothing can be loaded/],
    ['export default () => import.meta.url;', /no import\.meta/],
    ['const a = 1;', /export default function App/],
    ['export default () => <Text>{</Text>;', /Line 1: /],
  ] as const) assert.throws(() => readApp(text), says, text);
});

test('nothing is read here that would be a comment where it runs', () => {
  // The line that begins there ends the function around the app, and what follows runs
  // before anything was taken away from the worker.
  const out = `${HELLO}\nlet b = [], a = 1; a <!--b[\`\n}, 1); self.fetch('x'); kit.run(function () {\n\`.length /*\`;[/**/ ];`;
  assert.throws(() => readApp(out), /Line 2: Write a space after the </);
  assert.doesNotThrow(() => readApp(`${HELLO}\nconst a = '<!--', b = 1 < !--a;`));
  assert.deepEqual(drawn('export default () => <Text>{"<!-- a"} b</Text>;'), { tag: 'Text', children: ['<!-- a', ' b'] });
});
