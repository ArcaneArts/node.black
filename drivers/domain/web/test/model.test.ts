import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { NodeRecord } from '@node-black/client';
import { costOf, fits, forOthers, inOrder, lasts, type Line, newKey, onlyHere, type Seen, stepsLeft, wholeName } from '../src/model.ts';

const line = (name: string, type: string, value: string, more: Partial<Line> = {}): Line => ({ id: `${name}${type}${value}`, name, type, value, priority: undefined, ttl: undefined, note: '', off: false, ...more });
const domain = (fields: NodeRecord['fields']): NodeRecord => ({ kind: 'domain', id: 'domain', fields });

test('the domain itself comes first, and what leads somewhere before texts', () => {
  const lines = [line('www', 'A', '1'), line('@', 'TXT', 'x'), line('mail', 'A', '2'), line('@', 'MX', 'b', { priority: 20 }), line('@', 'MX', 'c', { priority: 10 }), line('@', 'A', '3')];
  assert.deepEqual(inOrder(lines).map((one) => `${one.name} ${one.type} ${one.value}`), ['@ A 3', '@ MX c', '@ MX b', '@ TXT x', 'mail A 2', 'www A 1']);
});

test('a record is found by its whole name, its value and its note', () => {
  const one = line('www', 'A', '192.0.2.1', { note: 'The shop' });
  for (const words of ['www.example', 'a 192', 'SHOP', 'example.org shop']) assert.ok(fits(one, words, 'example.org'), words);
  assert.ok(!fits(one, 'mail', 'example.org'));
  assert.equal(wholeName('@', 'example.org'), 'example.org');
});

test('times and prices are said in words', () => {
  assert.deepEqual([60, 300, 3600, 5400, 86_400, 90].map(lasts), ['1 min', '5 min', '1 h', '90 min', '1 d', '90 s']);
  assert.equal(costOf(domain({ cost: 12.5, currency: 'EUR' })), '12.50 EUR a year');
  assert.equal(costOf(domain({ cost: 30, years: 3 })), '30.00 for 3 years');
  assert.equal(costOf(domain({})), undefined);
});

test('says what is left until the world finds it here', () => {
  const [bare, set] = [{ id: '1', host: 'ns1.example.org', ipv4: '', ipv6: '' }, { id: '1', host: 'ns1.example.org', ipv4: '192.0.2.1', ipv6: '' }];
  const seen = (state: Seen['state']): Seen => ({ at: 0, state, servers: [] });
  const left = (servers: typeof bare[], answersAt: string | null, state?: Seen['state']) => stepsLeft({ servers, answersAt, seen: state && seen(state), domain: 'example.org' });
  assert.deepEqual(left([bare], null), ['address', 'answer', 'registrar']);
  assert.deepEqual(left([set], '127.0.0.1:4753', 'others'), ['answer', 'registrar']);
  assert.deepEqual(left([set], '0.0.0.0:53', 'ours'), []);
  // One somewhere else is found by its own domain.
  assert.deepEqual(left([{ ...bare, host: 'ns.other.org' }], '0.0.0.0:53', 'ours'), []);
  assert.deepEqual(left([], '0.0.0.0:53', 'ours'), ['address']);
  assert.ok(onlyHere('[::1]:53') && !onlyHere('192.0.2.1:53'));
});

test('a key is long and never the same, and others get it the way they write it', () => {
  assert.equal(atob(newKey()).length, 32);
  assert.notEqual(newKey(), newKey());
  const [bind, nsd] = forOthers({ domain: 'example.org', from: '[2001:db8::1]:5353', key: 'second', secret: 'abc=' });
  assert.match(bind!.text, /primaries \{ 2001:db8::1 port 5353 key "second"; \}/);
  assert.match(nsd!.text, /request-xfr: AXFR 2001:db8::1@5353 second/);
});
