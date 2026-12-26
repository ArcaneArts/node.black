import type { Entry } from '@node-black/client';
import assert from 'node:assert/strict';
import { registerHooks } from 'node:module';
import { test } from 'node:test';

// The client's index has hooks in it, which Node cannot read. This needs only
// its refs.
registerHooks({ resolve: (what, context, next) => (what === '@node-black/client' ? { url: new URL('../../client/src/refs.ts', import.meta.url).href, shortCircuit: true } : next(what, context)) });
const { covers, flat, isLoose, keptOut, mapOf, openedBy, throughLimits, toSay, used, wayTo, without, withIt } = await import('../src/reach.ts');

const TOP = { id: 'root', name: 'Tidewater' };
const folder = (id: string, above: string[], more: Partial<Entry> = {}): Entry => ({ ref: `node:${id}`, name: id, kind: 'folder', holds_nodes: true, level: 'write', above: ['root', ...above].map((one) => ({ ref: `node:${one}`, name: one })), facts: {}, ...more } as Entry);
const folders = [folder('users', []), folder('photos', []), folder('summer', ['photos']), folder('archive', ['photos']), folder('projects', []), folder('api', ['projects']), folder('code', ['projects', 'api'], { kind: 'repository' }), folder('launch', ['projects', 'api']), folder('boathouse', ['projects']), folder('attic', ['projects', 'boathouse']), folder('legal', [], { level: null }), folder('scans', ['users', 'sam']), folder('taxes', ['users', 'sam'])];
const map = mapOf({ top: TOP, folders, own: { id: 'sam', name: 'Your own folder', open: true }, users: 'users' });
const names = (all: { id: string }[]) => all.map((one) => one.id);

test('the map has the own folder first, what is closed last, and no other people', () => {
  assert.deepEqual(names(map.children), ['sam', 'photos', 'projects', 'legal']);
  assert.deepEqual(names(flat(map)), ['root', 'sam', 'scans', 'taxes', 'photos', 'archive', 'summer', 'projects', 'api', 'code', 'launch', 'boathouse', 'legal']);
  assert.equal(map.children.at(-1)?.shut, true);
  const shut = mapOf({ top: TOP, folders, own: { id: 'sam', name: "Sam's own folder", open: false }, users: 'users' });
  assert.deepEqual(shut.children[0], { id: 'sam', name: "Sam's own folder", shut: true, children: [] });
});

test('a key has at most what its avatar has', () => {
  const all = { level: 'write' as const, only: null };
  assert.equal(throughLimits('admin', all, map, 'scans'), 'write');
  assert.equal(throughLimits('admin', { level: 'admin', only: null }, map, 'scans'), 'admin');
  assert.equal(throughLimits('read', all, map, 'scans'), 'read');
  assert.equal(throughLimits(null, all, map, 'legal'), null);
  const one = { level: 'read' as const, only: ['api'] };
  assert.deepEqual(['root', 'projects', 'api', 'code', 'boathouse'].map((id) => throughLimits('admin', one, map, id)), [null, null, 'read', 'read', null]);
});

test('what somebody is kept out of is said once, for the outermost folder', () => {
  const reaches = (id: string) => !['api', 'code', 'launch', 'legal'].includes(id);
  assert.deepEqual(names(keptOut(map, reaches)), ['api', 'legal']);
  // A conversation in the folder of somebody else is not a part of the organization.
  const talk = { ...folders[0], ref: 'node:talk', name: 'Mika', above: [], level: 'write' } as unknown as (typeof folders)[number];
  const more = mapOf({ top: TOP, folders: [...folders, talk], own: null, users: 'users' });
  assert.ok(flat(more).some((one) => one.id === 'talk'));
  assert.deepEqual(names(keptOut(more, (id) => id !== 'talk' && reaches(id))), ['api', 'legal']);
});

test('a folder is named only if it says more than the folder around it', () => {
  const say = (levels: Record<string, 'read' | 'write' | 'admin' | null>, given: string[], until: Record<string, number> = {}) => {
    const has = (id: string) => ({ level: wayTo(map, id).map((one) => levels[one.id]).findLast((one) => one !== undefined) ?? null, given: given.includes(id) ? { level: levels[id] ?? 'read', until: until[id] ?? null } : undefined }) as const;
    const said = toSay(flat(map).filter((one) => given.includes(one.id)), map, has);
    return Object.fromEntries(Object.entries(said).filter(([, all]) => all.length > 0).map(([what, all]) => [what, names(all)]));
  };
  // Write on the top, less in one folder and Admin of another.
  assert.deepEqual(say({ root: 'write', photos: 'read', projects: 'admin', legal: null }, ['root', 'photos', 'projects']), { change: ['root'], only: ['photos'], decide: ['projects'] });
  assert.deepEqual(say({ root: 'admin', api: 'admin' }, ['root', 'api']), { change: ['root'], decide: ['root'] }, 'given twice, said once');
  assert.deepEqual(say({ root: 'read', projects: 'write', photos: 'read' }, ['root', 'projects', 'photos']), { change: ['projects'], open: ['root'] });
  assert.deepEqual(say({ root: 'write', projects: 'write' }, ['root', 'projects'], { root: 99 }), { change: ['root', 'projects'] }, 'what stays when the rest ends is said');
  assert.deepEqual(say({ projects: null, api: 'write' }, ['api']), { change: ['api'] });
});

test('closing a folder keeps everything beside it, and opening it again is enough', () => {
  const left = without(['root'], map, 'api');
  assert.deepEqual(left.toSorted(), ['boathouse', 'legal', 'photos', 'sam']);
  assert.equal(covers(left, map, 'code'), false);
  assert.equal(covers(left, map, 'attic'), false, 'attic is not on the map, so it is not covered by its name');
  assert.deepEqual(without(['api', 'scans'], map, 'api'), ['scans']);
  assert.deepEqual(without(['code', 'scans'], map, 'api'), ['scans'], 'what was inside goes too');
  assert.deepEqual(withIt(['code', 'launch', 'scans'], map, 'projects'), ['scans', 'projects']);
});

test('what was opened counts for the nearest folder on the map', () => {
  const line = (above: string[], times: number) => ({ at: 0, last: 0, name: 'x', ref: 'node:x', times, who: { user: null, through: null, really: null }, above: above.map((one) => ({ ref: `node:${one}`, name: one })) }) as never;
  const opened = openedBy([line(['root', 'projects', 'api'], 3), line(['root', 'projects', 'boathouse', 'attic'], 2), line(['root', 'projects', 'api', 'code'], 5)], map);
  assert.deepEqual([...(opened ?? [])], [['api', 3], ['boathouse', 2], ['code', 5]]);
  assert.deepEqual(used(opened ?? new Map(), map), ['api', 'boathouse']);
  assert.equal(isLoose(null, ['api', 'boathouse'], map), true);
  assert.equal(isLoose(['api', 'boathouse'], ['api', 'boathouse'], map), false);
  assert.equal(openedBy([{ at: 0, last: 0, name: 'x', ref: 'node:x', times: 1, who: { user: null, through: null, really: null } } as never], map), null);
});
