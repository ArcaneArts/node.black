import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { ActionDef, FieldDef, Input, Kind, OpId } from '../src/generated.ts';
import { hasPath, nodeOf, partOf, pathOf, refInto, refToRecord, refWith, targetOf, TOP } from '../src/refs.ts';
import { LONG, type PlayedDriver, standIn, THEN } from '../src/stand-in/index.ts';
import { Problem } from '../src/wire.ts';

const wrong = async (run: Promise<unknown>): Promise<string> => run.then(() => 'fine', (e: unknown) => (e instanceof Problem ? e.wrong.error : String(e)));

test('refs are written the way nbk-core writes them', () => {
  assert.equal(refInto('node:k29x', 'src/my file é.rs'), 'node:k29x/src/my%20file%20%C3%A9.rs');
  assert.deepEqual(partOf('node:k29x/src/my%20file%20%C3%A9.rs'), { kind: 'path', path: 'src/my file é.rs' });
  assert.equal(refToRecord('k29x', 'event', 'a b'), 'node:k29x#event/a%20b');
  assert.deepEqual(partOf('node:k29x#event/a%20b'), { kind: 'record', type: 'event', id: 'a b' });
  assert.equal(nodeOf('node:k29x#event/ev1'), 'k29x');
  assert.deepEqual(partOf('node:k29x'), { kind: 'node' });
  for (const ref of ['node:k29x', 'node:k29x/a/b%20c', 'node:k29x#event/a%20b']) assert.equal(refWith('k29x', partOf(ref)), ref);
  // Typed by hand, and not written right.
  assert.deepEqual(partOf('node:k29x/100% sure'), { kind: 'path', path: '100% sure' });
});

test('only what can be reached from the top has a path', async () => {
  const wire = standIn();
  const brief = await wire.run('get', { ref: 'node:brief' });
  assert.deepEqual([pathOf(brief), targetOf(brief)], ['/projects/api/launch brief.md', '/projects/api/launch brief.md']);
  assert.deepEqual([pathOf({ ref: TOP, above: [], name: 'Tidewater' }), hasPath({ ref: TOP, above: [], name: 'Tidewater' })], ['/', true]);
  // Claude has the folder and nothing above it.
  const theirs = await wire.other('claude', 'get', { ref: 'node:brief' });
  assert.deepEqual([pathOf(theirs), targetOf(theirs)], ['api/launch brief.md', 'node:brief']);
});

/** What each person may do, by the rules in docs/DESIGN.md. */
const MAY: [node: string, dana: string | null, sam: string | null, lee: string | null, claude: string | null][] = [
  ['top', 'admin', 'write', 'read', null],
  ['projects', 'admin', 'admin', 'read', null],
  ['api', 'admin', 'admin', 'write', 'write'],
  ['brief', 'admin', 'admin', 'write', 'write'],
  // Limited, and shared with Claude alone.
  ['contracts', 'admin', 'admin', null, 'read'],
  ['lease', 'admin', 'admin', null, 'read'],
  ['legal', 'admin', null, null, null],
  // Running the organization does not open what is somebody's own.
  ['sam', null, 'admin', null, null],
  ['taxes-2025', null, 'admin', null, null],
  ['claude', 'admin', null, 'admin', 'admin'],
];

test('everybody gets the level that the rules give them', async () => {
  const wire = standIn();
  for (const [node, ...levels] of MAY) {
    for (const [i, user] of ['dana', 'sam', 'lee', 'claude'].entries()) {
      const level = await wire.other(user, 'get', { ref: `node:${node}` }).then((one) => one.level, () => null);
      assert.equal(level, levels[i], `${user} on ${node}`);
    }
  }
});

test('nobody gets past their level with any operation', async () => {
  const wire = standIn();
  const refused: [user: string, op: OpId, input: Record<string, unknown>, error: string][] = [
    ['lee', 'write', { ref: 'node:handbook', text: 'x' }, 'no_access'],
    ['lee', 'create', { in: 'node:projects', name: 'x.md' }, 'no_access'],
    ['lee', 'share', { ref: 'node:api', user: 'claude', level: 'read' }, 'no_access'],
    ['lee', 'list', { ref: 'node:contracts' }, 'no_access'],
    ['lee', 'read', { ref: 'node:lease' }, 'not_found'],
    ['sam', 'list', { ref: 'node:legal' }, 'no_access'],
    ['dana', 'list', { ref: 'node:sam' }, 'no_access'],
    ['dana', 'read', { ref: 'node:taxes-2025' }, 'not_found'],
    ['claude', 'get', { ref: 'node:handbook' }, 'not_found'],
    ['sam', 'delete', { ref: 'node:support' }, 'no_access'],
  ];
  for (const [user, op, input, error] of refused) assert.equal(await wrong(wire.other(user, op, input as Input<OpId>)), error, `${user}: ${op} ${JSON.stringify(input)}`);
});

test('searching and finding show only what somebody can open', async () => {
  const wire = standIn();
  const found = async (user: string, text: string) => (await wire.other(user, 'search', { text })).items.map((one) => one.title);
  assert.deepEqual(await found('sam', 'taxes'), ['taxes', 'taxes 2025.pdf']);
  assert.deepEqual(await found('dana', 'taxes'), []);
  assert.deepEqual(await found('claude', 'handbook'), []);
  assert.deepEqual((await wire.other('claude', 'find', { shape: 'events' })).items.map((one) => one.name), ['launch']);
  const suggested = async (user: string, text: string) => (await wire.other(user, 'suggest', { text })).map((one) => one.name);
  assert.equal((await suggested('sam', 'tax'))[0], 'taxes');
  assert.deepEqual(await suggested('dana', 'taxes'), []);
  assert.ok((await wire.other('claude', 'suggest', { text: 'da', what: 'people' })).every((one) => one.user));
});

test('a search understands what the real one does', async () => {
  const wire = standIn();
  const search = async (text: string, more: Partial<Input<'search'>> = {}) => (await wire.run('search', { text, ...more })).items;
  const [lease] = await search('slipway');
  assert.deepEqual([lease?.entry.name, lease?.page], ['lease 2026.pdf', { number: 3, name: 'Page 3' }]);
  assert.equal(lease?.text.slice(...(lease.marks[0] ?? [0, 0])), 'slipway');
  const [said] = await search('boats from:claude is:comment');
  assert.deepEqual([said?.title, said?.by?.name, partOf(said?.ref ?? '').kind], ['Comment on launch brief.md', 'Claude', 'record']);
  assert.deepEqual((await search('launch', { under: 'node:launch' })).map((one) => one.title), ['Launch call']);
  assert.deepEqual((await search('launch kind:cal in:projects')).map((one) => one.title), ['launch', 'Launch call']);
  assert.deepEqual(await search('lease before:2026-01-01'), []);
  assert.deepEqual((await search('"harbor master" -pier')).map((one) => one.title), []);
  assert.ok((await search('"harbor master"')).some((one) => one.title === 'lease 2026.pdf'));
  assert.ok((await search('readme')).some((one) => partOf(one.ref).kind === 'path'), 'a file in a repository');
  // What somebody had open last is offered first, and only to them.
  await wire.run('arrive', { ref: 'node:lease', screen: 's1' });
  assert.equal((await wire.run('suggest', { text: '' }))[0]?.name, 'lease 2026.pdf');
  assert.notEqual((await wire.other('dana', 'suggest', { text: '' }))[0]?.name, 'lease 2026.pdf');
  wire.behind(true);
  assert.equal((await wire.run('search', { text: 'nowhere' })).reading, true);
});

test('a call is news to everybody who can open the node, and what two say to each other is not', async () => {
  const wire = standIn({ me: 'sam' });
  const [heard, said]: [string[], unknown[]] = [[], []];
  wire.watch({}, (event) => event.type === 'call' && heard.push(event.call?.who.map((one) => one.user.name).join(', ') ?? 'over'));
  wire.watch({ on: ['node:api'] }, (event) => event.type === 'live' && said.push(event.values));
  await wire.other('dana', 'join_call', { ref: 'node:api', screen: 'd1' });
  const { call } = await wire.run('join_call', { ref: 'node:api', screen: 's1', sound: true });
  assert.deepEqual((await wire.run('calls', {})).map((one) => one.who.length), [2]);
  await wire.other('dana', 'signal_call', { ref: 'node:api', screen: 'd1', to: 's1', values: { is: 'hello' } });
  await wire.run('signal_call', { ref: 'node:api', screen: 's1', to: 'd1', values: { is: 'hello' } });
  await wire.run('leave_call', { ref: 'node:api', screen: 's1' });
  await wire.other('dana', 'leave_call', { ref: 'node:api' });
  await new Promise((done) => setTimeout(done));
  assert.deepEqual(heard, ['Dana', 'Dana, Sam', 'Dana', 'over']);
  assert.deepEqual(said, [{ is: 'hello', from: 'd1', to: 's1' }]);
  assert.equal(await wrong(wire.run('join_call', { ref: 'node:api', screen: 's1', id: call.id })), 'not_found');
});

test('names follow the rules of the tree', async () => {
  const wire = standIn();
  const create = (name: string, rename = false) => wire.run('create', { in: 'node:api', name, rename });
  assert.equal(await wrong(create('readme.MD')), 'taken');
  assert.equal((await create('README.md', true)).entry.name, 'README 2.md');
  assert.equal(await wrong(create('a/b')), 'bad_input');
  assert.equal(await wrong(create('  ')), 'bad_input');
  assert.equal(await wrong(create('é'.repeat(200))), 'bad_input');
  assert.equal(await wrong(wire.run('move', { ref: 'node:projects', to: 'node:api' })), 'refused');
});

test('it holds the awkward things the screens are tried with', async () => {
  const wire = standIn();
  const archive = await wire.run('list', { ref: '/photos/archive' });
  assert.equal(archive.items.length, 1000);
  assert.ok(archive.next !== null);
  assert.equal(LONG.length, 200);
  const minutes = await wire.run('get', { ref: `/projects/boathouse/${LONG}` });
  assert.equal(pathOf(minutes), `/projects/boathouse/${LONG}`);
  assert.equal((await wire.run('history', { ref: 'node:handbook', limit: 1000 })).items.length, 342);
});

test('what a driver lists in a node can be listed, read, and reached by its path', async () => {
  const wire = standIn({ me: 'sam' });
  const names = async (ref: string) => (await wire.run('list', { ref })).items.map((one) => one.name);
  assert.deepEqual(await names('node:code'), ['main']);
  assert.deepEqual(await names('/projects/api/code/main'), ['README.md', 'src', 'docs']);
  const file = await wire.run('get', { ref: '/projects/api/code/main/src/main.rs' });
  assert.equal(file.ref, 'node:code/main/src/main.rs');
  assert.equal(pathOf(file), '/projects/api/code/main/src/main.rs');
  assert.match((await wire.run('read', { ref: file.ref })).text ?? '', /fn main/);
  assert.equal(await wrong(wire.run('get', { ref: 'node:code/main/nothing' })), 'not_found');
  assert.equal(await wrong(wire.other('claude', 'list', { ref: 'node:boathouse' })), 'not_found');
});

test('there is one AI at a time, a key has at most what it was given, and a morning can be undone and put back', async () => {
  const wire = standIn({ me: 'sam' });
  const all = await wire.run('connections', {});
  assert.deepEqual(all.filter((one) => one.kind === 'mcp').map((one) => one.name), ['Claude on my laptop']);
  assert.deepEqual(all.filter((one) => one.kind === 'key').map((one) => one.name), ['photo frame', 'Editor at work', 'tide table script']);
  assert.equal(await wrong(wire.other('lee', 'connections', { user: 'sam' })), 'no_access');
  assert.equal((await wire.other('dana', 'connections', { user: 'lee' })).length, 3);

  const day = THEN - 12 * 3_600_000;
  const seen = await wire.run('undo_since', { since: day, through: 'laptop', preview: true });
  assert.equal(seen.changes.length, 19);
  assert.deepEqual(seen.skipped.map((one) => [one.name, one.why.why]), [['launch brief.md', 'changed_since'], ['launch brief.md', 'changed_since']]);
  const undone = await wire.run('undo_since', { since: day, through: 'laptop' });
  assert.equal((await wire.run('undo_since', { since: day, through: 'laptop', preview: true })).changes.length, 0);
  await wire.run('undo', { changes: undone.by });
  assert.equal((await wire.run('undo_since', { since: day, through: 'laptop', preview: true })).changes.length, 19);

  const { connection, key } = await wire.run('connect', { name: 'backup', kind: 'key', level: 'admin', only: ['/photos'] });
  assert.deepEqual([connection.limits, key.startsWith('nbk_')], [{ level: 'admin', only: ['photos'] }, true]);
  await wire.run('set_connection', { id: connection.id, on: false });
  assert.equal((await wire.run('connections', {})).find((one) => one.id === connection.id)?.on, false);
});

test('a way in goes to another avatar, and there is one of each', async () => {
  const wire = standIn({ me: 'sam' });
  const on = async (user?: string) => (await wire.run('connections', { user })).filter((one) => one.kind === 'mcp' && one.on).map((one) => one.name);
  const made = await wire.run('add_avatar', { name: 'Helper' });
  assert.deepEqual([made.person, made.mcp, made.connects.map((one) => one.id)], [false, false, ['sam']]);
  await wire.run('take_way_in', { way: 'mcp', to: made.id });
  assert.deepEqual([await on(), await on(made.id)], [[], ['Claude on my laptop']]);
  assert.equal(await wrong(wire.run('take_way_in', { way: 'mcp' })), 'refused');
  await wire.run('connect', { name: 'Another', kind: 'mcp', user: made.id });
  assert.deepEqual(await on(made.id), ['Another']);
  // A person who moves looks after the avatar they leave.
  const next = await wire.run('add_avatar', { name: 'Sam at work' });
  const left = await wire.run('take_way_in', { way: 'person', to: next.id });
  assert.deepEqual([left.person, left.connects.map((one) => one.id)], [false, [next.id]]);
  assert.equal((await wire.run('avatars', {})).items.find((one) => one.id === next.id)?.person, true);
});

test('what is personal is given to its owner, and told to nobody else', async () => {
  const field = (id: string, holds: FieldDef['holds']): FieldDef => ({ id, name: id, holds, required: false, indexed: false, worked_out: false });
  const act = (id: string): ActionDef => ({ id, name: id, needs: 'read', on: null, below: false, can_wait: true, undo: 'automatic', adds: null, anyone: false, input: [field('n', 'number')] });
  const kind: Kind = {
    id: 'log', name: 'Log', backing: 'owned', sync: 'records', extensions: [], input: [], activity: [], runners: [], provides: [], notices: [], live: [], defined_by: null, copy_last: [], holds_nodes: false, settings: [], tucked: false,
    records: [{ id: 'line', personal: false, file: null, of: null, fields: [field('n', 'number')] }, { id: 'mark', personal: true, file: null, of: null, fields: [field('n', 'number')] }], actions: [act('mark'), act('write')],
  };
  const driver: PlayedDriver = {
    manifest: { id: 'log', version: '0', contract: 0, kinds: [kind] },
    act: ({ action, input }) => ({ changes: [{ put: action === 'mark' ? { kind: 'mark', id: 'here', fields: input } : { kind: 'line', id: `l${String(input.n)}`, fields: input } }], said: 'did it' }),
    // How many lines come after somebody's own mark.
    status: ({ records }) => {
      const mark = Number(records.find((one) => one.kind === 'mark')?.fields.n ?? 0);
      return { health: 'fine', stats: [{ id: 'unread', name: 'unread', count: records.filter((one) => one.kind === 'line' && Number(one.fields.n) > mark).length }] };
    },
  };
  const lines = [1, 2, 3].map((n) => ({ kind: 'line', id: `l${n}`, fields: { n } }));
  const wire = standIn({ world: (all) => ({ ...all, drivers: [...all.drivers, driver], nodes: [...all.nodes, { id: 'log', name: 'log', kind: 'log', parent: 'api', records: lines, personal: { lee: [{ kind: 'mark', id: 'here', fields: { n: 1 } }] } }] }) });
  const heard: string[] = [];
  wire.watch({ on: [], after: null }, (event) => event.type === 'changed' && heard.push(event.it.said[0]?.text ?? ''));
  const ref = 'node:log';
  const marks = async (user: string) => (await wire.other(user, 'query', { ref, query: { kind: 'mark', limit: 10 } })).items.map((one) => one.fields.n);
  const unread = async (user: string) => (await wire.other(user, 'get_status', { ref })).stats[0]?.count;
  assert.deepEqual([await marks('lee'), await marks('sam'), await marks('dana')], [[1], [], []]);
  assert.deepEqual([await unread('lee'), await unread('sam')], [2, 3]);
  await wire.other('dana', 'call', { ref, action: 'mark', input: { n: 3 } });
  assert.deepEqual([await marks('lee'), await marks('sam'), await marks('dana')], [[1], [], [3]]);
  assert.equal(await wrong(wire.other('sam', 'get_record', { ref: 'node:log#mark/here' })), 'not_found');
  assert.equal((await wire.other('sam', 'activity', { under: ref })).items.length, 0);
  await wire.other('dana', 'call', { ref, action: 'write', input: { n: 4 } });
  await new Promise((resolve) => setTimeout(resolve, 5));
  // Sam watches, and heard of the line and not of the mark.
  assert.deepEqual(heard, ['did it']);
  assert.deepEqual([await unread('lee'), await unread('dana')], [3, 1]);
});

test('somebody who is removed leaves their things to somebody else, and can come back', async () => {
  const wire = standIn({ me: 'dana' });
  const input = { user: 'lee', to: 'sam' };
  const plan = await wire.run('remove_avatar', { ...input, preview: true });
  assert.equal(plan.folder, null);
  assert.equal(await wrong(wire.run('remove_avatar', { user: 'dana', to: 'sam' })), 'refused');
  assert.equal(await wrong(wire.run('remove_avatar', { user: 'lee', to: 'lee' })), 'bad_input');
  assert.equal(await wrong(wire.other('sam', 'remove_avatar', input)), 'no_access');
  const names = async (more = {}) => (await wire.run('avatars', more)).items.map((one) => `${one.name} ${one.state}`);
  const before = await names();
  assert.ok(before.includes('Lee on'), 'a preview changes nothing');
  const opens = () => wire.other('lee', 'get', { ref: 'node:api' }).then((one) => one.level);
  const had = await opens();
  const { folder, ...did } = await wire.run('remove_avatar', input, { request: 'r1' });
  const { folder: _, ...would } = plan;
  assert.deepEqual(did, would, 'what the preview said');
  assert.equal(folder?.name, plan.things > 0 ? 'From Lee' : undefined);
  assert.ok(!(await names()).some((one) => one.startsWith('Lee')));
  assert.ok((await names({ gone: true })).includes('Lee gone'), 'the name stays for history');
  assert.equal(await wrong(wire.run('get', { ref: 'node:lee' })), 'not_found');
  await wire.run('undo', { requests: ['r1'], changes: [] });
  assert.deepEqual(await names(), before);
  assert.equal(await opens(), had);
});

test('a kind alone finds all of it, and names and links lead somewhere', async () => {
  const wire = standIn();
  const files = await wire.run('search', { text: '', kind: 'file' });
  assert.ok(files.items.length > 5);
  const changed = files.items.slice(0, 8).map((one) => one.entry.changed);
  assert.deepEqual(changed, changed.toSorted((a, b) => Number(b) - Number(a)), 'the latest first');
  assert.deepEqual((await wire.run('suggest', { text: 'laun' })).map((one) => one.name), ['launch', 'launch brief.md']);
  assert.deepEqual((await wire.run('suggest', { text: 'da', what: 'people' })).map((one) => [one.name, one.user?.id]), [['Dana', 'dana']]);
  await wire.run('write', { ref: 'node:readme', text: 'See [the brief](node:brief).' });
  assert.deepEqual((await wire.run('backlinks', { ref: 'node:brief' })).items.map((one) => one.entry.name), ['README.md']);
});
