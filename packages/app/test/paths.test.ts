import type { Client } from '@node-black/client';
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { load } from './load.ts';

const { Problem } = await load<typeof import('@node-black/client')>('@node-black/client');
const { isNotThere } = await load<typeof import('../src/closed.ts')>('/src/closed.ts');
const { pathLinks, pathsIn } = await load<typeof import('../src/paths.ts')>('/src/paths.ts');

test('a path is looked for where it could end, the longest first', () => {
  assert.deepEqual(pathsIn('Look at /booking/how it works.md, please'), ['/booking/how it works.md, please', '/booking/how it works.md', '/booking/how it', '/booking/how']);
  // A name can end in one, such as `plan (1)`.
  assert.deepEqual(pathsIn('(/plan.md)'), ['/plan.md)', '/plan.md']);
  assert.deepEqual(pathsIn('It is in /booking.'), ['/booking.', '/booking']);
  // No path at all, or one that is a link or code already.
  for (const text of ['yes/no', '1/2 of it', 'and / or', '`/etc/hosts`', '[plan](/plan.md)', 'https://boats.example/at/x', '```\n/a/b\n```']) assert.deepEqual(pathsIn(text), [], text);
});

test('it becomes a link once it leads somewhere, and each is asked for once', async () => {
  const there: Record<string, string> = { '/booking': 'booking', '/booking/how it works.md': 'how it works.md', '/a [b]': 'a [b]' };
  const asked: string[] = [];
  const client = { ask: async (_: string, { ref }: { ref: string }) => { asked.push(ref); const name = there[ref]; if (!name) throw new Problem({ error: 'not_found', what: ref }); return { ref: `node:${name.length}`, name }; } } as unknown as Client;
  let text = '';
  const links = pathLinks(client, (words, by) => { text = text.replace(words, () => by); links.look(text); });
  const type = async (to: string) => { text = to; links.look(text); await new Promise((later) => setTimeout(later, 260)); };
  // The folder could still be the beginning of a longer path.
  await type('/booking');
  assert.equal(text, '/booking');
  await type('/booking/how');
  await type('See /booking/how it works.md');
  assert.equal(text, 'See [how it works.md](node:15)');
  const before = asked.length;
  await type('See /booking/how it works.md again');
  assert.equal(text, 'See [how it works.md](node:15) again');
  assert.ok(asked.length <= before + 1, asked.join(', '));
  // At the end, it is one when the message goes out.
  assert.equal(links.finish('It is in /booking'), 'It is in [booking](node:7)');
  assert.equal(links.finish('It is in /nowhere'), 'It is in /nowhere');
  await type('/a [b] ');
  assert.equal(text, '[a \\[b\\]](node:5) ');
});

test('only a server that says so means that there is nothing', () => {
  assert.equal(isNotThere(new Problem({ error: 'not_found', what: '/launch' })), true);
  assert.equal(isNotThere(new Problem({ error: 'bad_input', field: 'ref', why: 'is no path' })), true);
  // Its disk is gone, or something else is wrong with it. Nobody removed anything.
  assert.equal(isNotThere(new Problem({ error: 'unavailable', what: 'the disk of this server' })), false);
  assert.equal(isNotThere(new Problem({ error: 'broken', why: 'the server cannot use its storage' })), false);
  assert.equal(isNotThere(new Error('a mistake in the page')), false);
});
