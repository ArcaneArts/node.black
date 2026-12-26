// What a server could do that has everything it is given, and changes it.

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { codeOf, follow, lockIdentity, makeBox, makeLink, nameOf, newIdentity, newKey, openBox, publicOf, readIdentity, seal, toBytes, toText, unlockIdentity, unseal, Unopened, unwrapIdentity, type Where, wrapIdentity } from '../src/keys.ts';

const VAULT = 'node:k29x';
const at = (more: Partial<Where> = {}): Where => ({ vault: VAULT, id: 'entry1', part: 'hide', ...more });

test('an entry opens where it belongs, and nowhere else', () => {
  const key = newKey();
  const keys = new Map([[1, key]]);
  const value = { password: 'hunter2 — ü 🗝', fields: { 0: '9041' } };
  const sealed = seal(1, key, at(), value);
  assert.deepEqual(unseal(keys, at(), sealed), value);
  for (const where of [at({ vault: 'node:other' }), at({ id: 'entry2' }), at({ part: 'show' }), at({ part: 'link' })]) assert.throws(() => unseal(keys, where, sealed), Unopened);
  // Two fields of the place cannot be moved into each other.
  const odd = seal(1, key, at({ id: 'a\nhide' }), value);
  assert.throws(() => unseal(keys, at({ id: 'a' }), odd), Unopened);
  // With another key, or as another generation of the same one.
  assert.throws(() => unseal(new Map([[1, newKey()]]), at(), sealed), Unopened);
  assert.throws(() => unseal(new Map([[1, key], [2, key]]), at(), sealed.replace('v1.1.', 'v1.2.')), Unopened);
});

test('whatever is changed on the way is noticed', () => {
  const key = newKey();
  const keys = new Map([[1, key]]);
  const sealed = seal(1, key, at(), { a: 1 });
  const [version = '', gen = '', text = ''] = sealed.split('.');
  const bytes = toBytes(text);
  for (let i = 0; i < bytes.length; i++) {
    const other = bytes.slice();
    other[i] = (other[i] ?? 0) ^ 1;
    assert.throws(() => unseal(keys, at(), `${version}.${gen}.${toText(other)}`), Unopened, `byte ${i}`);
  }
  for (const bad of ['', '.', 'v1', 'v1.1', 'v1.1.', `v2.1.${text}`, `v1.01.${text}`, `v1.1e0.${text}`, `v1.1.${text}.x`, `v1.1.${text.slice(0, -4)}`, `v1.1.${text}!`, 'null']) assert.throws(() => unseal(keys, at(), bad), Unopened, bad);
});

test('the length of an entry says little, and the same thing twice looks different', () => {
  const key = newKey();
  const long = (password: string) => seal(1, key, at(), { password }).length;
  assert.equal(long('a'), long('a'.repeat(200)));
  assert.notEqual(long('a'), long('a'.repeat(300)));
  const all = new Set(Array.from({ length: 200 }, () => seal(1, key, at(), 'same')));
  assert.equal(all.size, 200);
});

test('a box is for one person, one vault and nobody else', async () => {
  const [sam, dana] = [await newIdentity(), await newIdentity()];
  const key = newKey();
  const to = { vault: VAULT, for: 'sam' };
  const box = await makeBox(await publicOf(sam), to, 3, key);
  const opened = await openBox(sam, box, to);
  assert.deepEqual([opened.gen, toText(opened.key)], [3, toText(key)]);
  await assert.rejects(openBox(dana, box, to), Unopened);
  // The server hands Sam the box of another vault, or one that is for Dana.
  await assert.rejects(openBox(sam, box, { ...to, vault: 'node:other' }), Unopened);
  await assert.rejects(openBox(sam, box, { ...to, for: 'dana' }), Unopened);
  for (const bad of ['', 'x', toText(new Uint8Array(40)), box.slice(0, -8)]) await assert.rejects(openBox(sam, bad, to), Unopened);
  // Nothing in it says for whom it is, or what is inside.
  const seen = new TextDecoder('latin1').decode(toBytes(box));
  assert.ok(seen.startsWith('age-encryption.org/v1\n'));
  for (const word of ['sam', VAULT, await publicOf(sam), toText(key)]) assert.ok(!seen.includes(word), word);
});

test('a new key has to come from somebody who had the one before', () => {
  const [one, two, three] = [newKey(), newKey(), newKey()];
  const links = [{ gen: 2, link: makeLink(VAULT, 2, two, one) }, { gen: 3, link: makeLink(VAULT, 3, three, two) }];
  const keys = follow(VAULT, 3, three, links);
  assert.deepEqual([1, 2, 3].map((gen) => nameOf(keys.get(gen)!)), [one, two, three].map(nameOf));
  // The server makes a key of its own. It cannot say what was before it.
  const own = newKey();
  assert.throws(() => follow(VAULT, 4, own, [...links, { gen: 4, link: makeLink(VAULT, 4, newKey(), three) }]), Unopened);
  // It can make up a whole chain, and then the first one has another name than the
  // one that a device remembers.
  const madeUp = follow(VAULT, 2, own, [{ gen: 2, link: makeLink(VAULT, 2, own, newKey()) }]);
  assert.notEqual(nameOf(madeUp.get(1)!), nameOf(one));
  // Or leave a step out, or give one twice.
  assert.throws(() => follow(VAULT, 3, three, links.slice(1)), Unopened);
  assert.throws(() => follow(VAULT, 3, three, [{ gen: 2, link: links[1]!.link }, links[1]!]), Unopened);
  assert.throws(() => follow('node:other', 3, three, links), Unopened);
});

test('somebody who is out reads nothing that was written since', () => {
  const [old, next] = [newKey(), newKey()];
  const theirs = new Map([[1, old]]);
  const link = makeLink(VAULT, 2, next, old);
  const written = seal(2, next, at(), 'new password');
  assert.throws(() => unseal(theirs, at(), written), Unopened);
  assert.throws(() => unseal(new Map([[2, old]]), at(), written), Unopened);
  assert.throws(() => unseal(new Map([[1, old], [2, old]]), at({ id: 'vault', part: 'link' }), link), Unopened);
});

test('your key goes to another device, or behind a passkey, and only there', async () => {
  const [mine, device, other] = [await newIdentity(), await newIdentity(), await newIdentity()];
  const wrapped = await wrapIdentity(await publicOf(device), mine);
  assert.equal(await unwrapIdentity(device, wrapped), mine);
  await assert.rejects(unwrapIdentity(other, wrapped), Unopened);
  const answer = crypto.getRandomValues(new Uint8Array(32));
  const locked = lockIdentity(answer, 'sam', mine);
  assert.equal(unlockIdentity(answer, 'sam', locked), mine);
  assert.throws(() => unlockIdentity(crypto.getRandomValues(new Uint8Array(32)), 'sam', locked), Unopened);
  assert.throws(() => unlockIdentity(answer, 'dana', locked), Unopened);
});

test('a key is found in the file somebody kept', async () => {
  const mine = await newIdentity();
  assert.equal(readIdentity(`# a vault\r\n# public key: ${await publicOf(mine)}\r\n${mine}\r\n`), mine);
  assert.throws(() => readIdentity('nothing here'), Unopened);
});

test('a code is short, always the same, and different for every key', async () => {
  const keys = await Promise.all(Array.from({ length: 50 }, async () => publicOf(await newIdentity())));
  const codes = keys.map(codeOf);
  assert.equal(new Set(codes).size, 50);
  assert.ok(codes.every((code) => /^(?:[0-9A-HJKMNP-TV-Z]{4}-){2}[0-9A-HJKMNP-TV-Z]{4}$/.test(code)), codes[0]);
  // Written down, so that another version of this never shows another one.
  assert.equal(codeOf('age1ql3z7hjy54pw3hyww5ayyfg7zqgvc7w3j2elw8zmrj2kg5sfn9aqmcac8p'), 'WMWS-J72C-0XHY');
});
