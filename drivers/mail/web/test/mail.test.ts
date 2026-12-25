import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { Entry, Level, NodeRecord, Only } from '@node-black/client';
import type { Field } from '@node-black/ui';
import { givenOf, startOf, wrongIn } from '../src/given.ts';
import { domainOf, frontOf, inTurn } from '../src/own.ts';
import { frameOf, inWords, isRich, quoteAt, textPage } from '../src/page.ts';
import { sendersOf, signedBy, writesFrom } from '../src/senders.ts';
import { borderOf, slicesOf } from '../src/slices.ts';
import { passes } from '../src/views.ts';
import { answerHere } from '../src/answer.ts';
import { type Letter, personOf } from '../src/model.ts';
import { soon } from '../src/when.ts';
import { Problem } from '../../../../packages/client/src/wire.ts';
import { wordsFor } from '../../../../packages/ui/src/words.ts';

test('folds away what a text quotes, and nothing else', () => {
  const at = (text: string) => quoteAt(text.split('\n'));
  assert.equal(at('Yes\n\nDana wrote:\n> a\n> b'), 2);
  assert.equal(at('Yes\n\nOn Thu, 24 Dec 2026\nDana <d@x.org> wrote:\n> a\n\n> b\n'), 2);
  assert.equal(at('I agree\nDana wrote:\n> a'), 1, 'words of their own stay in sight');
  assert.equal(at('Yes\n> a\nI agree with that.'), 3, 'answers between the lines stay in sight');
  assert.equal(at('No quote:\n'), 2);
  assert.equal(at('> only a quote'), 0);
  const page = textPage('Yes\n\nDana wrote:\n> a');
  assert.match(page, /<div class="text">Yes<\/div><details>/);
});

test('a text can never be more than text', () => {
  const page = textPage('<img src=x onerror=alert(1)> https://a.example/?q="><script>x</script> http://b.example/x.');
  assert.doesNotMatch(page, /<img|<script/);
  assert.match(page, /<a href="http:\/\/b\.example\/x">/);
  assert.match(page, /href="https:\/\/a\.example\/\?q=&amp;?|href="https:\/\/a\.example\/\?q=/);
  assert.doesNotMatch(page, /javascript:/);
});

test('outside pictures come from our server, and only when asked for', () => {
  const page = { text: '', html: '<p><img data-picture="picture/2.png"><img alt="x" data-outside="outside-700/3.png" width="9"></p><table data-outside-background="outside-700/4.png"></table>' };
  const address = (path: string) => `/read/${path}?a=1&b=2`;
  const closed = frameOf(page, '', address);
  assert.deepEqual(closed.match(/<img[^>]*>/g), ['<img src="/read/picture/2.png?a=1&amp;b=2">'], 'what came with it is shown');
  assert.doesNotMatch(closed, /read\/outside| background="/);
  assert.match(closed, /default-src 'none'/);
  const open = frameOf(page, '', address, true);
  assert.match(open, /<img alt="x" src="\/read\/outside-700\/3\.png\?a=1&amp;b=2" width="9">/);
  assert.match(open, /<table background="\/read\/outside-700\/4\.png/);
});

test('pictures may come from where the server is, also in an app for a phone', () => {
  const page = { text: 'Hello' };
  const from = (address: string) => /img-src (\S*) /.exec(frameOf(page, '', (path) => address + path))?.[1];
  Object.assign(globalThis, { location: { href: 'tauri://localhost/apps/mail' } });
  try {
    assert.equal(from('nbk://localhost/read/'), 'nbk:');
    assert.equal(from('http://nbk.localhost/read/'), 'http://nbk.localhost');
    Object.assign(globalThis, { location: { href: 'https://files.example.org/apps/mail' } });
    assert.equal(from('/v1/read/'), 'https://files.example.org');
  } finally {
    Reflect.deleteProperty(globalThis, 'location');
  }
});

test('a page without looks of its own gets ours', () => {
  assert.equal(isRich({ text: '', html: '<div>Hello, what color is it? <b>Red</b></div>' }), false);
  assert.equal(isRich({ text: '', html: '<div style="color:#333">Hello</div>' }), true);
  assert.equal(isRich({ text: '', html: '<p style="font-size:14px;background-color:#fff">x</p>' }), true);
  assert.equal(isRich({ text: 'only text' }), false);
});

test('every warning has words', () => {
  assert.match(inWords({ what: 'link', says: 'a.example', goes: 'b.example' }), /a\.example.*b\.example/);
  assert.match(inWords({ what: 'hidden_text' }), /hidden/);
  assert.match(inWords({ what: 'known_name', usual: 'dana@a.example', is: 'eve@b.example' }), /dana@a\.example.*eve@b\.example/);
  assert.match(inWords({ what: 'several_senders', who: ['Dana <dana@a.example>', 'eve@b.example'] }), /Dana.*eve/);
});

test('slices of time touch and do not overlap', () => {
  assert.deepEqual(slicesOf([]), [{ from: undefined, below: undefined }]);
  assert.deepEqual(slicesOf([90, 50]), [{ from: 90, below: undefined }, { from: 50, below: 90 }, { from: undefined, below: 50 }]);
  const rows = (...at: number[]) => at.map((one) => ({ kind: 'thread', id: String(one), fields: { at: one } }));
  // The second has nothing older than 60 yet, so what is below that is not sure.
  assert.equal(borderOf([{ items: rows(100, 40), more: true }, { items: rows(90, 60), more: true }], 'at'), 60);
  assert.equal(borderOf([{ items: rows(100, 40), more: true }, { items: rows(90), more: false }], 'at'), 40);
  assert.equal(borderOf([{ items: rows(1), more: false }], 'at'), undefined);
});

test('tests on fields hold as they do on the server', () => {
  const fields = { inbox: 5, folders: ['inbox', 'sent'], subject: 'Big Plans', unread: null };
  const holds = (field: string, is: Only['is'], value: unknown) => passes([{ field, is, value }], fields);
  assert.ok(holds('inbox', 'there', null) && holds('unread', 'missing', null) && holds('snoozed', 'missing', null));
  assert.ok(holds('folders', 'has', 'sent') && !holds('folders', 'has', 'sen'));
  const [yes, no] = [{ field: 'inbox', is: 'there' as const, value: null }, { field: 'unread', is: 'there' as const, value: null }];
  assert.ok(passes([{ any: [no, yes] }, { none: [no] }, { all: [] }], fields));
  assert.ok(!passes([{ all: [yes, no] }], fields) && !passes([{ any: [] }], fields) && !passes([{ none: [yes] }], fields));
  assert.ok(holds('subject', 'has', 'plans') && !holds('inbox', 'below', 5) && holds('inbox', 'at_least', 5));
});

test('names and addresses', () => {
  assert.deepEqual(personOf('"Lee, Dana" <d@x.org>'), { name: 'Lee, Dana', address: 'd@x.org' });
  assert.deepEqual(personOf('d@x.org'), { name: 'd@x.org', address: 'd@x.org' });
  assert.deepEqual(personOf('<d@x.org>'), { name: 'd@x.org', address: 'd@x.org' });
});

test('later means a time on the clock of whoever says it', () => {
  const at = (timeZone: string, now: string) => {
    const time = Date.parse(now);
    const says = new Intl.DateTimeFormat('en-GB', { timeZone, weekday: 'short', day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' });
    return Object.fromEntries(soon(wordsFor({ now: () => time, timeZone, hour12: false }), time).map((one) => [one.name, says.format(one.at).replace(/\bat /, '')]));
  };
  // A Thursday afternoon, and in Auckland already Friday morning.
  const berlin = at('Europe/Berlin', '2026-12-24T14:00:00Z');
  assert.deepEqual([berlin['This evening'], berlin.Tomorrow, berlin['On the weekend'], berlin['Next week']], ['Thu 24 Dec, 18:00', 'Fri 25 Dec, 08:00', 'Sat 26 Dec, 09:00', 'Mon 28 Dec, 08:00']);
  const auckland = at('Pacific/Auckland', '2026-12-24T21:00:00Z');
  assert.deepEqual([auckland.Tomorrow, auckland['On the weekend'], auckland['Next week']], ['Sat 26 Dec, 08:00', 'Sat 26 Dec, 09:00', 'Mon 28 Dec, 08:00']);
  // The clocks change on the Sunday between.
  assert.equal(at('Europe/Berlin', '2027-03-27T12:00:00Z')['Next week'], 'Mon 29 Mar, 08:00');
  assert.equal(at('Europe/Berlin', '2026-12-24T18:00:00Z')['This evening'], undefined, 'it is evening already');
});

test('an answer made here is the one the driver would make', () => {
  const own = [{ address: 'sam@x.org', signature: 'Sam' }, { address: 'support@x.org', signature: 'Support' }];
  const letter = { id: 'm1', from: 'dana@y.org', name: 'Dana', to: ['Sam <Support@x.org>', 'lee@y.org'], cc: ['Sam <sam@x.org>', 'LEE@y.org'], replyTo: [], subject: 'Plans', mine: false } as unknown as Letter;
  assert.deepEqual(answerHere(letter, 'reply', own), { answers: 'm1', how: 'reply', quote: true, to: ['Dana <dana@y.org>'], cc: [], from: 'support@x.org', text: '\n\nSupport', subject: 'Re: Plans' });
  assert.deepEqual(answerHere(letter, 'all', own).cc, ['lee@y.org'], 'everybody once, and never ourselves');
  assert.deepEqual(answerHere({ ...letter, replyTo: ['list@y.org'] }, 'reply', own).to, ['list@y.org']);
  assert.deepEqual(answerHere({ ...letter, mine: true, from: 'sam@x.org', to: ['dana@y.org'] }, 'reply', own).to, ['dana@y.org'], 'writing again to whoever did not answer');
  const forward = answerHere({ ...letter, subject: 'fwd: Plans' }, 'forward', own);
  assert.deepEqual([forward.to, forward.subject], [[], 'fwd: Plans']);
  assert.equal(answerHere(letter, 'reply', []).text, undefined);
});

test('says what is wrong where somebody can see it', () => {
  const fields: Field[] = [{ id: 'password', name: 'Password', holds: 'secret' }, { id: 'imap_host', name: 'Server', holds: 'text', when: (values) => values.servers === true }];
  const wrong = (field: string) => new Problem({ error: 'bad_input', field, why: 'It is wrong.' });
  assert.deepEqual(wrongIn(wrong('password'), fields, {}), { password: 'It is wrong.' });
  assert.deepEqual(wrongIn(wrong('imap_host'), fields, {}), { '': 'It is wrong.' }, 'nobody sees that field');
  assert.deepEqual(wrongIn(wrong('imap_host'), fields, { servers: true }), { imap_host: 'It is wrong.' });
  assert.deepEqual(wrongIn(wrong('user'), fields, {}), { '': 'It is wrong.' }, 'there is no such field');
  assert.deepEqual(wrongIn(new Error('No connection'), fields, {}), { '': 'No connection' });
});

test('signs in again with the servers that were typed in', () => {
  const account = { kind: 'account', id: 'account', fields: { address: 'a@b.example', imap_host: 'mail.b.example', imap_port: 1143, imap_tls: 'later', state: 'stuck' } };
  assert.deepEqual(startOf(account), { address: 'a@b.example', imap_host: 'mail.b.example', imap_port: 1143, imap_tls: 'later' });
  assert.deepEqual(startOf(undefined), {});
  assert.deepEqual(givenOf({ address: 'a@b.example', servers: false, name: '', imap_port: 1143, smtp_port: undefined }), { address: 'a@b.example', imap_port: 1143 });
});

test('a new letter comes from your own address, and not from a shared one', () => {
  const inbox = (ref: string, home: string, level: Level) => ({ ref, name: ref, level, above: [{ name: 'Home', ref: 'node:top' }, { name: home, ref: `node:${home}` }] }) as unknown as Entry;
  const [shared, own, look] = [inbox('node:support', 'office', 'write'), inbox('node:mail', 'sam', 'admin'), inbox('node:look', 'sam', 'read')];
  assert.equal(writesFrom([shared, own], 'node:sam'), own);
  assert.equal(writesFrom([shared, look], 'node:sam'), shared, 'one for reading only is no place to write from');
  assert.equal(writesFrom([look], 'node:sam'), undefined);
  const identity = (address: string, fields = {}): NodeRecord => ({ kind: 'identity', id: address, fields: { address, ...fields } });
  const all = sendersOf(own, [identity('b@x.example'), identity('a@x.example', { first: true, name: 'Sam' })], { kind: 'choices', id: 'c', fields: { signature: 'Sam' } });
  assert.deepEqual(all.map((one) => [one.name, one.signature]), [['Sam <a@x.example>', 'Sam'], ['b@x.example', 'Sam']], 'the one it uses by itself comes first');
  const [signed] = sendersOf(own, [identity('a@x.example', { signature: 'The office' })], undefined);
  assert.equal(signed?.signature, 'The office', 'without one of their own it is the one of the address');
  assert.deepEqual(sendersOf(look, [identity('c@x.example')], undefined), []);
});

test('another sender brings another signature, and leaves the words alone', () => {
  assert.equal(signedBy('Hello\n\nSam', 'Sam', 'Tidewater'), 'Hello\n\nTidewater');
  assert.equal(signedBy('Hello', '', 'Tidewater'), 'Hello\n\nTidewater');
  assert.equal(signedBy('Hello\n\nSam', 'Sam', ''), 'Hello');
  assert.equal(signedBy('Hello\n\nYour Sam', 'Sam', 'Tidewater'), 'Hello\n\nYour Sam', 'somebody changed it');
});

test('a new address is typed with or without its end, and copies of a domain have none', () => {
  for (const typed of ['hello', ' Hello ', 'hello@plover.example', 'HELLO@Plover.example']) assert.equal(frontOf(typed, 'plover.example'), 'hello');
  assert.equal(frontOf('hello@other.example', 'plover.example'), 'hello@other.example', 'left as it is, so that the domain can say what is wrong');
  const node = (name: string) => ({ ref: `node:${name}` as const, name });
  const all = [
    domainOf(node('a'), { name: 'a.example', on: false, elsewhere: false }), domainOf(node('b'), { name: 'b.example', on: true, elsewhere: false }),
    domainOf(node('copy'), { name: 'copy.example', on: true, elsewhere: true }), domainOf(node('silent'), undefined),
  ];
  assert.deepEqual(inTurn(all).map((one) => one.name), ['b.example', 'a.example', 'silent']);
});

test('the driver only gets what it takes, whatever else the form asks', () => {
  const values = { way: 'elsewhere', domain: 'node:d', front: 'hello', servers: true, address: 'sam@example.org', password: 'x', name: '', imap_host: 'imap.example.org', imap_port: 993, smtp_tls: null };
  assert.deepEqual(givenOf(values), { address: 'sam@example.org', password: 'x', imap_host: 'imap.example.org', imap_port: 993 });
});
