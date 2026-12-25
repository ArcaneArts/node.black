import assert from 'node:assert/strict';
import { test } from 'node:test';
import { load } from './load.ts';

const { pathIn, readOpen, toOpen } = await load<typeof import('../src/open/address.ts')>('/src/open/address.ts');
const { readRoute } = await load<typeof import('../src/route.ts')>('/src/route.ts');

test('the address of a link leads to what it shows, and to something in it', () => {
  const back = (address: string) => readOpen(readRoute(address));
  assert.deepEqual(back('/open/link_a'), { link: 'link_a', path: '/' });
  for (const path of ['/', '/a.md', '/deep/über uns/50% off?.md', '/v1/list']) assert.deepEqual(back(toOpen('link_a', path)), { link: 'link_a', path });
  // `/open/<key>/v1/…` is the server's. A folder with that name is behind `at`.
  assert.equal(toOpen('link_a', '/v1/list'), '/open/link_a/at/v1/list');
  assert.equal(back('/at/open/link_a'), null);
  assert.equal(back('/open'), null);
});

test('a path begins below what the link shows, whose own name is not in it', () => {
  const work = { ref: 'node:w', name: 'work' } as const;
  assert.equal(pathIn({ above: [], name: 'work' }), '/');
  assert.equal(pathIn({ above: [work], name: 'a.md' }), '/a.md');
  assert.equal(pathIn({ above: [work, { ref: 'node:d' as const, name: 'deep' }], name: 'b.md' }), '/deep/b.md');
});
