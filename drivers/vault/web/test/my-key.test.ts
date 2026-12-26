// Your own key in one browser, whatever the account says about it.

import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { Client } from '@node-black/client';
import { publicOf } from '../src/keys.ts';
import { MyKey } from '../src/my-key.ts';

function browser(choices: Record<string, unknown> = {}): { key: MyKey; choices: Record<string, unknown>; kept: Map<string, unknown> } {
  const kept = new Map<string, unknown>();
  const client = {
    me: 'sam',
    ask: async () => ({ values: { ...choices } }),
    do: (_: string, { values }: { values: Record<string, unknown> }) => {
      for (const [name, value] of Object.entries(values)) if (value === null) delete choices[name]; else choices[name] = value;
      return { done: Promise.resolve({}) };
    },
    place: () => ({ get: async (key: string) => kept.get(key), set: async (key: string, value: unknown) => void kept.set(key, value), remove: async (key: string) => void kept.delete(key), keys: async () => [...kept.keys()] }),
  } as unknown as Client;
  return { key: new MyKey(client), choices, kept };
}

test('a key is made once, and found again', async () => {
  const { key, choices } = browser();
  const mine = await key.find();
  assert.ok(mine);
  assert.equal(choices['vault/public'], await publicOf(mine));
  assert.equal(await key.find(), mine);
});

test('whoever changes what the account says takes no key away', async () => {
  // An AI or a script on the account can do that.
  const { key, choices, kept } = browser();
  const mine = (await key.find())!;
  const its = await publicOf(mine);
  choices['vault/public'] = 'age1other';
  assert.equal(await key.find(), undefined);
  assert.equal(await key.before(its), mine);
  // They believe it and begin again. What only the first one opens is not lost.
  const next = await key.begin();
  assert.notEqual(next, mine);
  assert.equal(await key.find(), next);
  assert.equal(await key.before(its), mine);
  assert.equal(await key.before(await publicOf(next)), next);
  assert.equal(await key.before('age1other'), undefined);
  // Neither is there in the open.
  assert.ok(![...kept.values()].some((one) => JSON.stringify(one).includes('AGE-SECRET')));
});
