import assert from 'node:assert/strict';
import { test } from 'node:test';
import { codeAt, readCodes } from '../src/codes.ts';
import { about, type Entry, fits, hiddenIn, hiddenOf, hostOf, inOrder, join, linkOf, SORTS, sectionOf, type Seen, seenOf, sent, split } from '../src/entries.ts';
import { newPassword } from '../src/password.ts';

const WHOLE: Entry = {
  sort: 'login', title: 'Harbor', section: 'Work', user: 'sam', addresses: ['https://harbor.example.org'], password: 'hunter2', totp: 'JBSWY3DPEHPK3PXP', notes: 'mind the gap',
  fields: [{ name: 'Berth', value: '12', hidden: false }, { name: 'PIN', value: '9041', hidden: true }, { name: 'PIN', value: '7777', hidden: true }], passkey: { site: 'harbor.example.org', key: 'MIGH-private' },
};

test('what is hidden is not in what is seen, and nothing is lost', () => {
  const { show, hide } = split(WHOLE);
  const seen = JSON.stringify(show);
  for (const secret of ['hunter2', 'JBSWY3DPEHPK3PXP', 'mind the gap', '9041', '7777', 'private']) assert.ok(!seen.includes(secret), secret);
  assert.deepEqual(sent(join(show, hide)), sent(WHOLE));
  assert.deepEqual(show.has, ['password', 'totp', 'notes', 'passkey']);
  assert.deepEqual([hiddenIn(hide, 'fields/2'), hiddenIn(hide, 'password'), hiddenIn(hide, 'fields/0'), hiddenIn(hide, 'value')], ['7777', 'hunter2', undefined, undefined]);
});

test('finding looks only at what is seen', () => {
  const { show } = split(WHOLE);
  for (const words of ['harb', 'SAM work', 'berth 12', 'pin']) assert.ok(fits(show, words), words);
  for (const words of ['hunter2', '9041', 'gap', 'harbor lee']) assert.ok(!fits(show, words), words);
});

test('sections people made come first, then the rest by what it is', () => {
  const seen = (title: string, sort: Seen['sort'], section?: string) => ({ seen: { sort, title, has: [], ...(section && { section }) } as Seen });
  const all = inOrder([seen('PORT', 'variable'), seen('b10', 'login'), seen('b9', 'login'), seen('Z', 'login', 'Work'), seen('A', 'note')]);
  assert.deepEqual(all.map((one) => `${sectionOf(one.seen)}: ${one.seen.title}`), ['Work: Z', 'Sign-ins: b9', 'Sign-ins: b10', 'Notes: A', 'Variables: PORT']);
});

test('an address opens, and never runs anything', () => {
  assert.deepEqual(['harbor.example.org/x', 'http://a.org', 'javascript:alert(1)', 'data:text/html,x', 'file:///etc/passwd', 'nbk:x', ''].map(linkOf), ['https://harbor.example.org/x', 'http://a.org/', undefined, undefined, undefined, undefined, undefined]);
  assert.deepEqual(['https://www.harbor.example.org/x', 'harbor.example.org', 'not an address'].map(hostOf), ['harbor.example.org', 'harbor.example.org', 'not an address']);
});

test('codes are those of the standard, and the same as the server makes', async () => {
  const one = 'GEZDGNBVGY3TQOJQ';
  const secrets = { SHA1: one.repeat(2), SHA256: `${one.repeat(3)}GEZA`, SHA512: `${one.repeat(6)}GEZDGNA` } as const;
  for (const [seconds, ...codes] of [[59, '94287082', '46119246', '90693936'], [1_111_111_109, '07081804', '68084774', '25091201'], [20_000_000_000, '65353130', '77737706', '47863826']] as const) {
    for (const [i, way] of (['SHA1', 'SHA256', 'SHA512'] as const).entries()) {
      const code = await codeAt(readCodes(`otpauth://totp/x?secret=${secrets[way]}&algorithm=${way}&digits=8`), seconds * 1000);
      assert.equal(code.digits, codes[i], `${way} at ${seconds}`);
    }
  }
  assert.deepEqual(readCodes(' jbsw-y3dp ehpk 3pxp= ').key, readCodes('JBSWY3DPEHPK3PXP').key);
  for (const bad of ['', 'hunter1', 'otpauth://hotp/x?secret=JBSWY3DP', 'otpauth://totp/x', 'https://x.org/?secret=JBSWY3DP']) assert.throws(() => readCodes(bad), (e: Error) => bad === '' || !e.message.includes(bad));
});

test('a new password has what was asked for, and is never the same', () => {
  const all = Array.from({ length: 400 }, () => newPassword({ length: 20, digits: true, signs: true }));
  assert.equal(new Set(all).size, 400);
  assert.ok(all.every((one) => one.length === 20 && /[a-z]/.test(one) && /[A-Z]/.test(one) && /\d/.test(one) && /[^\w]|_/.test(one)));
  assert.ok(all.every((one) => !/[l1I0O]/.test(one)));
  assert.match(newPassword({ length: 1, digits: false, signs: false }), /^[a-zA-Z]{8}$/);
  // Every letter is about as likely as the others.
  const many = new Map<string, number>();
  for (let i = 0; i < 3000; i++) for (const letter of newPassword({ length: 32, digits: false, signs: false })) many.set(letter, (many.get(letter) ?? 0) + 1);
  const counts = [...many.values()];
  assert.equal(many.size, 49);
  assert.ok(Math.max(...counts) / Math.min(...counts) < 1.25, `${Math.min(...counts)} to ${Math.max(...counts)}`);
});

test('an entry that somebody made with another program can still be shown', () => {
  // The server cannot look into it, so anything can be in there.
  for (const odd of [null, 5, 'x', [], {}, { title: { a: 1 }, sort: 'constructor', addresses: 'x', fields: 7, has: { password: true } }, { fields: [null, { name: 3, value: {} }], has: ['password', 'evil', 1], addresses: [1, 'https://harbor.example.org'] }]) {
    const seen = seenOf(odd);
    assert.ok(typeof seen.title === 'string' && SORTS.includes(seen.sort));
    for (const one of [...(seen.addresses ?? []), ...(seen.fields ?? []).flatMap((field) => [field.name, field.value ?? '']), ...seen.has]) assert.equal(typeof one, 'string');
    assert.ok(fits(seen, '') && typeof about(seen) === 'string');
    assert.equal(typeof join(seen, hiddenOf(odd)).title, 'string');
  }
  const whole: Entry = { sort: 'login', title: 'Harbor', section: 'Work', user: 'sam', addresses: ['harbor.example.org'], password: 'p', totp: 't', notes: 'n', fields: [{ name: 'PIN', value: '1', hidden: true }, { name: 'Berth', value: '2', hidden: false }], passkey: { site: 'harbor.example.org', key: 'k' } };
  const { show, hide } = split(whole);
  assert.deepEqual([seenOf(show), hiddenOf(hide)], [show, hide]);
});
