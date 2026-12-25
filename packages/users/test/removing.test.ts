import type { Removal } from '@node-black/client';
import assert from 'node:assert/strict';
import { registerHooks } from 'node:module';
import { test } from 'node:test';

// The index of the components has React in it, which Node cannot read here.
registerHooks({ resolve: (what, context, next) => (what === '@node-black/ui' ? { url: new URL('../../ui/src/words.ts', import.meta.url).href, shortCircuit: true } : next(what, context)) });
const { whatHappens } = await import('../src/removing.ts');

const person = (id: string, name: string, avatar = false) => ({ id, name, avatar });
const crumb = (name: string) => ({ ref: `node:${name}` as const, name });
const nothing: Removal = { user: person('lee', 'Lee'), to: person('sam', 'Sam'), folder: null, things: 0, bytes: 0, admin_of: [], closed: 0, shares: 0, connections: 0, avatars: [] };
const says = (more: Partial<Removal>) => whatHappens({ ...nothing, ...more }).map((one) => `${one.name}: ${one.value}`);

test('it says what goes over, and leaves out what does not happen', () => {
  assert.deepEqual(says({}), ['Sam gets: Nothing, because their folder is empty']);
  assert.deepEqual(says({ things: 1, bytes: 2_000_000, shares: 3, connections: 1, avatars: [person('claude', 'Claude', true)] }), [
    'Sam gets: 1 thing, 2.0 MB, in a new folder called "From Lee"', 'Lee loses: access to 3 things', 'Cut off: 1 browser, device or AI', 'Avatars: Claude loses an AI that Lee connected',
  ]);
});

test('folders that whoever decides cannot open are counted, and never lost in a long list', () => {
  const runs = (names: string[], closed: number) => says({ admin_of: names.map(crumb), closed })[1];
  assert.equal(runs(['api'], 0), 'Sam becomes Admin of: api');
  assert.equal(runs([], 1), 'Sam becomes Admin of: 1 folder you cannot open');
  assert.equal(runs(['api', 'photos'], 2), 'Sam becomes Admin of: api, photos, and 2 more you cannot open');
  assert.equal(runs(['a', 'b', 'c', 'd', 'e', 'f', 'g'], 3), 'Sam becomes Admin of: a, b, c, d, e, 2 others, and 3 more you cannot open');
});
