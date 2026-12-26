import assert from 'node:assert/strict';
import { test, type TestContext } from 'node:test';
import { Client, type ClientOptions, keyOf } from '../src/client.ts';
import type { Input, OpId } from '../src/generated.ts';
import { type Keep, memoryKeep } from '../src/keep.ts';
import { pathOf } from '../src/refs.ts';
import { standIn } from '../src/stand-in/index.ts';
import { Problem, Unreachable, type Wire } from '../src/wire.ts';

const settle = (ms = 0) => new Promise((resolve) => setTimeout(resolve, ms));
/** Long enough for an event to arrive and an answer to be asked for again. */
const calm = () => settle(130);

function open(t: TestContext, { wire = standIn() as Wire & Partial<ReturnType<typeof standIn>>, keep = memoryKeep(), ...more }: Partial<ClientOptions> & { wire?: Wire } = {}) {
  const problems: Error[] = [];
  const client = new Client({ wire, me: 'sam', keep, onProblem: (e) => problems.push(e), ...more });
  const stop = client.start();
  t.after(stop);
  return { client, problems, keep, stop };
}
/** Looks at something the way a screen does, and gives what is on screen. */
async function look<O extends OpId>(t: TestContext, client: Client, op: O, input: Input<O>) {
  let drawn = 0;
  t.after(client.subscribe(op, input, () => { drawn += 1; }));
  await calm();
  return { now: () => client.state(op, input), drawn: () => drawn };
}
const names = (state: { data: unknown }) => (state.data as { items: { name: string }[] } | undefined)?.items.map((one) => one.name);

test('the same question is asked once, however it is written', async (t) => {
  const wire = standIn();
  const { client } = open(t, { wire });
  await Promise.all([look(t, client, 'list', { ref: 'node:api', limit: 100 }), look(t, client, 'list', { limit: 100, ref: 'node:api' })]);
  assert.equal(wire.asked.get('list'), 1);
  assert.equal(keyOf('list', { b: 1, a: { d: 2, c: undefined } }), keyOf('list', { a: { d: 2 }, b: 1 }));
});

test('an unchanged answer stays the same object, so nothing is drawn for no reason', async (t) => {
  const { client } = open(t);
  const list = await look(t, client, 'list', { ref: 'node:api' });
  const before = list.now();
  client.do('trash', { ref: 'node:roof' });
  assert.equal(list.now(), before, 'something elsewhere was put in the trash');
});

test('a change shows before the server has answered', async (t) => {
  const wire = standIn({ wait: 30 });
  const { client } = open(t, { wire });
  const list = await look(t, client, 'list', { ref: 'node:api' });
  assert.ok(names(list.now())?.includes('README.md'));
  const { done } = client.do('trash', { ref: 'node:readme' });
  assert.ok(!names(list.now())?.includes('README.md'), 'still there');
  await done;
  assert.ok(!names(list.now())?.includes('README.md'), 'back after the answer');
  await calm();
  assert.ok(!names(list.now())?.includes('README.md'), 'back after asking again');
});

test('a color shows at once, and a picture once the server has it', async (t) => {
  const { client } = open(t, { wire: standIn({ wait: 30 }) });
  const list = await look(t, client, 'list', { ref: 'node:api' });
  const shown = () => list.now().data?.items.find((one) => one.ref === 'node:contracts')?.look ?? null;
  const teal = { hue: 180, saturation: 100 };
  client.do('customize', { ref: 'node:contracts', color: teal, emoji: '⛵' });
  assert.deepEqual(shown(), { color: teal, emoji: '⛵', picture: null });
  const { id } = await client.do('upload', {}, { bytes: new Blob(['x']) }).done;
  // Asked for any sooner, it would not be there, and count as one that is gone.
  const { done } = client.do('customize', { ref: 'node:contracts', picture: id });
  assert.equal(shown()?.picture, null, 'shown before it is there');
  await done;
  await calm();
  assert.deepEqual(shown(), { color: teal, emoji: null, picture: id });
  client.do('customize', { ref: 'node:contracts', color: { hue: 0, saturation: 0 }, picture: '' });
  assert.equal(shown(), null, 'taken away, but still there');
});

test('something new does not go away while the list is asked for again', async (t) => {
  const { client } = open(t, { wire: standIn({ wait: 30 }) });
  const list = await look(t, client, 'list', { ref: 'node:api' });
  const seen: boolean[] = [];
  const { done } = client.do('create', { in: 'node:api', name: 'oars.txt' }, { bytes: new Blob(['two']) });
  await done;
  t.after(client.subscribe('list', { ref: 'node:api' }, () => seen.push(Boolean(names(list.now())?.includes('oars.txt')))));
  assert.ok(names(list.now())?.includes('oars.txt'), 'gone right after the answer');
  await calm();
  assert.ok(seen.length > 0 && seen.every(Boolean), 'gone for a moment');
  assert.equal(names(list.now())?.filter((one) => one === 'oars.txt').length, 1);
});

test('a refused change is taken back, and somebody is told', async (t) => {
  const { client, problems } = open(t, { wire: standIn({ wait: 10 }) });
  const list = await look(t, client, 'list', { ref: 'node:api' });
  const { done } = client.do('move', { ref: 'node:readme', name: 'launch brief.md' });
  assert.equal(names(list.now())?.filter((one) => one === 'launch brief.md').length, 2, 'the guess');
  await assert.rejects(done, (e) => e instanceof Problem && e.wrong.error === 'taken');
  assert.equal(names(list.now())?.filter((one) => one === 'launch brief.md').length, 1);
  assert.deepEqual(problems.map((one) => one.message), ['There is something called launch brief.md here already']);
});

test('a new name counts everywhere from the first moment', async (t) => {
  const { client } = open(t);
  await look(t, client, 'get', { ref: '/projects/api/README.md' });
  const it = client.do('move', { ref: 'node:readme', name: 'rules.md' });
  assert.equal(client.entry('node:readme')?.name, 'rules.md');
  await it.done;
  assert.equal(client.entry('node:readme')?.name, 'rules.md');
});

test('something that moves leaves one list and arrives in the other', async (t) => {
  const { client } = open(t, { wire: standIn({ wait: 20 }) });
  const from = await look(t, client, 'list', { ref: 'node:api' });
  const to = await look(t, client, 'list', { ref: 'node:boathouse' });
  await look(t, client, 'get', { ref: 'node:boathouse' });
  const path = await look(t, client, 'get', { ref: 'node:readme' });
  const { done } = client.do('move', { ref: 'node:readme', to: 'node:boathouse' });
  const check = (when: string) => {
    assert.ok(!names(from.now())?.includes('README.md'), `${when}: still in the first`);
    assert.ok(names(to.now())?.includes('README.md'), `${when}: not in the second`);
    assert.equal(path.now().data && pathOf(path.now().data as never), '/projects/boathouse/README.md', when);
  };
  check('at once');
  await done;
  await calm();
  check('after');
});

test('what somebody else changes appears by itself', async (t) => {
  const wire = standIn();
  const { client } = open(t, { wire });
  const list = await look(t, client, 'list', { ref: 'node:api' });
  const above = await look(t, client, 'list', { ref: '/projects' });
  const changed = () => (above.now().data as { items: { name: string; changed_by: { user: { id: string } } }[] }).items.find((one) => one.name === 'api')?.changed_by.user.id;
  assert.equal(changed(), 'claude');
  await wire.other('dana', 'create', { in: 'node:api', name: 'tide table.md', text: 'low, high, low' });
  await calm();
  assert.ok(names(list.now())?.includes('tide table.md'));
  assert.equal(changed(), 'dana', 'the folder above says who changed something in it');
});

test('only what a change touches is asked for again', async (t) => {
  const wire = standIn();
  const { client } = open(t, { wire });
  await look(t, client, 'list', { ref: 'node:photos' });
  await look(t, client, 'list', { ref: 'node:api' });
  const before = wire.asked.get('list') ?? 0;
  await wire.other('dana', 'write', { ref: 'node:readme', text: 'new' });
  await calm();
  assert.equal(wire.asked.get('list'), before + 1);
});

test('an answer from before a change does not win over it', async (t) => {
  const inner = standIn();
  let release: (() => void) | undefined;
  let hold = false;
  // The second time, the list is read at once and arrives late.
  const wire: Wire = {
    ...inner,
    run: async (op, input, options) => {
      const answer = await inner.run(op, input, options);
      if (op === 'list' && hold) {
        hold = false;
        await new Promise<void>((resolve) => { release = resolve; });
      }
      return answer;
    },
  };
  const { client } = open(t, { wire });
  const list = await look(t, client, 'list', { ref: 'node:api' });
  hold = true;
  await inner.other('dana', 'write', { ref: 'node:readme', text: 'x' });
  await calm();
  assert.ok(release, 'the slow answer is on its way');
  await client.do('trash', { ref: 'node:readme' }).done;
  release();
  await settle(1);
  assert.ok(!names(list.now())?.includes('README.md'), 'the old answer brought it back');
  await calm();
  assert.ok(!names(list.now())?.includes('README.md'));
});

test('without a connection it shows what it had, and says that it is old', async (t) => {
  const wire = standIn();
  const { client } = open(t, { wire });
  const list = await look(t, client, 'list', { ref: 'node:api' });
  wire.plug(false);
  const other = await look(t, client, 'list', { ref: 'node:summer' });
  assert.ok(names(list.now())?.includes('README.md'));
  assert.equal(other.now().data, undefined);
  assert.ok(other.now().error instanceof Unreachable);
  wire.plug(true);
  await calm();
  assert.equal(names(other.now())?.length, 5, 'it comes once there is a connection');
  assert.equal(other.now().error, undefined);
});

test('changes made without a connection arrive later, in order and once', async (t) => {
  const wire = standIn();
  const { client, problems } = open(t, { wire });
  const list = await look(t, client, 'list', { ref: 'node:api' });
  wire.plug(false);
  client.do('move', { ref: 'node:readme', name: 'one.md' });
  client.do('move', { ref: 'node:readme', name: 'two.md' });
  client.do('move', { ref: 'node:readme', name: 'three.md' });
  await calm();
  assert.ok(names(list.now())?.includes('three.md'), 'it shows meanwhile');
  assert.deepEqual(client.onTheWay().map((one) => one.waiting), [true, true, true]);
  wire.plug(true);
  await calm();
  assert.equal(client.onTheWay().length, 0);
  assert.ok(names(list.now())?.includes('three.md'));
  const { items } = await wire.run('history', { ref: 'node:readme' });
  assert.deepEqual(items.slice(0, 3).map((one) => one.name), ['three.md', 'two.md', 'one.md']);
  assert.deepEqual(problems, []);
});

test('waiting changes survive closing the app', async (t) => {
  const wire = standIn();
  const keep = memoryKeep();
  const first = open(t, { wire, keep });
  await look(t, first.client, 'list', { ref: 'node:api' });
  wire.plug(false);
  first.client.do('trash', { ref: 'node:readme' });
  first.client.do('create', { in: 'node:api', name: 'written at sea.md', text: 'calm' });
  await calm();
  first.stop();
  const second = open(t, { wire, keep });
  const list = await look(t, second.client, 'list', { ref: 'node:api' });
  assert.equal(list.now().old, true);
  assert.ok(!names(list.now())?.includes('README.md'), 'it still shows as it was left');
  assert.equal(second.client.onTheWay().length, 2);
  wire.plug(true);
  await calm();
  const now = (await wire.run('list', { ref: 'node:api' })).items.map((one) => one.name);
  assert.ok(now.includes('written at sea.md') && !now.includes('README.md'));
  assert.deepEqual(await keep.all('change:'), []);
});

test('without a connection, a screen hears when it was last up to date', async (t) => {
  const wire = standIn();
  const keep = memoryKeep();
  const first = open(t, { wire, keep });
  await look(t, first.client, 'list', { ref: 'node:api' });
  const seen = first.client.lastSeen();
  assert.ok(seen > 0);
  wire.plug(false);
  first.stop();
  const second = open(t, { wire, keep });
  // It is drawn before this device has said what it knows.
  let drawn = second.client.lastSeen();
  const before = second.client.onTheWay();
  t.after(second.client.onStatus(() => { if (second.client.onTheWay() !== before) drawn = second.client.lastSeen(); }));
  assert.equal(drawn, 0);
  await calm();
  assert.equal(drawn, seen);
});

test('something made without a connection can be opened, written and renamed at once', async (t) => {
  const wire = standIn();
  const keep = memoryKeep();
  const first = open(t, { wire, keep });
  await look(t, first.client, 'get', { ref: 'node:api' });
  await look(t, first.client, 'list', { ref: 'node:api' });
  wire.plug(false);
  const [id, ref] = ['0'.repeat(32), `node:${'0'.repeat(32)}`];
  first.client.do('create', { in: 'node:api', id, name: 'new note.md', kind: 'file', text: 'calm' });
  const [node, text] = [await look(t, first.client, 'get', { ref }), await look(t, first.client, 'read', { ref })];
  assert.deepEqual([node.now().data?.name, node.now().data?.above.at(-1)?.name, node.now().loading], ['new note.md', 'api', false]);
  assert.equal(text.now().data?.text, 'calm');
  first.client.do('write', { ref, text: 'calm, and then not' });
  assert.equal((await first.client.ask('read', { ref })).text, 'calm, and then not');
  assert.ok((await first.client.ask('list', { ref: 'node:api' })).items.some((one) => one.ref === ref));
  first.client.do('move', { ref, name: 'wind.md' });
  assert.equal(text.now().data?.text, 'calm, and then not');
  assert.equal(node.now().data?.name, 'wind.md');
  await calm();
  first.stop();
  // The app was closed, and there is still no connection.
  const second = open(t, { wire, keep });
  const list = await look(t, second.client, 'list', { ref: 'node:api' });
  assert.ok(names(list.now())?.includes('wind.md'), `it has ${names(list.now())?.join(', ')}`);
  assert.equal((await look(t, second.client, 'read', { ref })).now().data?.text, 'calm, and then not');
  wire.plug(true);
  await calm();
  assert.equal((await wire.run('read', { ref })).text, 'calm, and then not');
  assert.equal((await wire.run('get', { ref })).name, 'wind.md');
  assert.ok(names(list.now())?.includes('wind.md'));
  assert.deepEqual([...first.problems, ...second.problems], []);
});

test('what was written without a connection never ends with a no', async (t) => {
  const wire = standIn();
  const keep = memoryKeep();
  const first = open(t, { wire, keep });
  for (const ref of ['node:api', 'node:contracts', 'node:readme', 'node:brief']) await look(t, first.client, 'get', { ref });
  const base = (await wire.run('read', { ref: 'node:readme' })).rev;
  wire.plug(false);
  const [folder, inside, late] = ['a', 'b', 'c'].map((one) => one.repeat(32));
  // The name is taken, by a folder nobody here could know of.
  first.client.do('create', { in: 'node:api', id: folder, name: 'launch brief.md', kind: 'folder' });
  first.client.do('create', { in: `node:${folder}`, id: inside, name: 'swell.md', kind: 'file', text: 'high' });
  first.client.do('write', { ref: `node:${inside}`, text: 'very high' });
  // The folder is thrown away meanwhile.
  first.client.do('create', { in: 'node:contracts', id: late, name: 'tide.md', kind: 'file', text: 'low' });
  // So is the page, and somebody else writes on the other one.
  first.client.do('write', { ref: 'node:brief', text: 'mine' });
  first.client.do('write', { ref: 'node:readme', base, text: 'from the boat' });
  await calm();
  first.stop();
  await wire.other('dana', 'write', { ref: 'node:readme', text: 'from the desk' });
  await wire.other('dana', 'trash', { ref: 'node:contracts' });
  const moved: string[] = [];
  const second = open(t, { wire, keep, onElsewhere: ({ name, above }) => moved.push(`${above.at(-1)?.name}/${name}`) });
  await calm();
  // Still without one, more is written on the same page. It counts as one change.
  second.client.do('write', { ref: 'node:brief', text: 'mine, and more' });
  await calm();
  assert.equal(second.client.onTheWay().filter((one) => one.input.ref === 'node:brief').length, 1);
  wire.plug(true);
  await settle(400);
  assert.deepEqual(second.client.onTheWay(), []);
  assert.deepEqual(await keep.all('change:'), []);
  assert.equal((await wire.run('read', { ref: `node:${inside}` })).text, 'very high');
  assert.equal((await wire.run('get', { ref: `node:${folder}` })).name, 'launch brief 2.md');
  const tide = await wire.run('get', { ref: `node:${late}` });
  assert.deepEqual([tide.name, tide.above.at(-1)?.ref], ['tide.md', 'node:sam']);
  assert.equal((await wire.run('read', { ref: 'node:readme' })).text, 'from the desk');
  const copy = (await wire.run('list', { ref: 'node:api' })).items.find((one) => one.name === 'README (from sam).md');
  assert.equal(copy && (await wire.run('read', { ref: copy.ref })).text, 'from the boat');
  assert.equal((await wire.run('read', { ref: 'node:brief' })).text, 'mine, and more');
  assert.deepEqual(moved.sort(), ['api/README (from sam).md', 'api/launch brief 2.md', 'sam/tide.md']);
  assert.deepEqual(second.problems, []);
});

test('a page that is gone when the words arrive gives them back', async (t) => {
  const wire = standIn();
  const { client, problems } = open(t, { wire });
  await look(t, client, 'get', { ref: 'node:readme' });
  wire.plug(false);
  const it = client.do('write', { ref: 'node:readme', text: 'only here' }, { quiet: true });
  const answer = assert.rejects(it.done, (e) => e instanceof Problem);
  await calm();
  await wire.other('sam', 'trash', { ref: 'node:readme' });
  await wire.other('sam', 'delete', { ref: 'node:readme' });
  wire.plug(true);
  await answer;
  await calm();
  const [copy] = (await wire.run('list', { ref: 'node:sam' })).items.filter((one) => one.name.startsWith('README'));
  assert.equal(copy && (await wire.run('read', { ref: copy.ref })).text, 'only here');
  assert.deepEqual(problems, []);
});

test('being signed out, or a full server, throws nothing away', async (t) => {
  const real = standIn();
  const keep = memoryKeep();
  let wrong: 'signed_out' | 'full' | undefined = 'signed_out';
  const wire: Wire = { ...real, run: async (op, input, options) => {
    if (wrong && op === 'write') throw new Problem(wrong === 'full' ? { error: wrong, what: 'server' } : { error: wrong });
    return real.run(op, input, options);
  } };
  let out = 0;
  const first = open(t, { wire, keep, onSignedOut: () => { out += 1; } });
  first.client.do('write', { ref: 'node:readme', text: 'half a sentence' });
  await calm();
  assert.ok(out > 0);
  first.stop();
  wrong = 'full';
  const second = open(t, { wire, keep });
  await calm();
  assert.equal(second.problems.length, 1);
  // Everything else goes on.
  await second.client.do('move', { ref: 'node:brief', name: 'later.md' }).done;
  second.stop();
  wrong = undefined;
  const third = open(t, { wire, keep });
  await calm();
  assert.equal((await real.run('read', { ref: 'node:readme' })).text, 'half a sentence');
  assert.deepEqual([third.problems, await keep.all('change:')], [[], []]);
});

test('comments waiting together keep distinct identities until the server answers', async (t) => {
  const wire = standIn();
  const { client } = open(t, { wire });
  const ref = 'node:readme';
  const comments = await look(t, client, 'comments', { ref });
  wire.plug(false);
  const waiting = ['First', 'Second'].map((text) => client.do('comment', { ref, text }).done);
  const items = () => comments.now().data?.items ?? [];
  const ids = items().map((one) => one.id);
  assert.equal(new Set(ids).size, 2);
  assert.equal(new Set(items().flatMap((one) => one.remarks.map((remark) => remark.id))).size, 2);
  await calm();
  assert.deepEqual(items().map((one) => one.id), ids);
  wire.plug(true);
  await Promise.all(waiting);
  await calm();
  assert.deepEqual(items().map((one) => one.remarks[0]?.text), ['First', 'Second']);
});

test('if the answer gets lost, the change is still made only once', async (t) => {
  const inner = standIn();
  let lose = 1;
  const wire: Wire = {
    ...inner,
    run: async (op, input, options) => {
      const answer = await inner.run(op, input, options);
      if (op === 'comment' && lose-- > 0) throw new Unreachable();
      return answer;
    },
  };
  const { client } = open(t, { wire });
  await client.do('comment', { ref: 'node:readme', text: 'Is this still true?' }).done;
  assert.equal((await inner.run('comments', { ref: 'node:readme' })).items.length, 1);
});

test('who has access is not changed later behind anybody\'s back', async (t) => {
  const wire = standIn();
  const { client, problems } = open(t, { wire });
  const access = await look(t, client, 'get_access', { ref: 'node:api' });
  wire.plug(false);
  const { done } = client.do('share', { ref: 'node:api', user: 'lee', level: 'admin' });
  await assert.rejects(done, Unreachable);
  assert.equal(client.onTheWay().length, 0);
  assert.equal(problems.length, 1);
  wire.plug(true);
  await calm();
  const lee = access.now().data?.users.find((one) => one.user.id === 'lee');
  assert.equal(lee?.level, 'write');
});

test('a change that cannot be kept does not look as if it was', async (t) => {
  const wire = standIn();
  const keep: Keep = { ...memoryKeep(), set: async (key) => { if (key.startsWith('change:')) throw new Error('The disk is full'); } };
  const { client, problems } = open(t, { wire, keep });
  const list = await look(t, client, 'list', { ref: 'node:api' });
  wire.plug(false);
  client.do('trash', { ref: 'node:readme' });
  await calm();
  assert.ok(names(list.now())?.includes('README.md'));
  assert.deepEqual(problems.map((one) => one.message), ['The disk is full']);
});

test('undo puts it back, also while it waits', async (t) => {
  const wire = standIn();
  const { client } = open(t, { wire });
  const list = await look(t, client, 'list', { ref: 'node:api' });
  const sent = client.do('trash', { ref: 'node:readme' });
  await sent.done;
  sent.undo();
  await calm();
  assert.ok(names(list.now())?.includes('README.md'), 'after it was sent');
  wire.plug(false);
  const waiting = client.do('trash', { ref: 'node:readme' });
  await calm();
  waiting.undo();
  assert.ok(names(list.now())?.includes('README.md'), 'while it waits');
  wire.plug(true);
  await calm();
  assert.ok(names(list.now())?.includes('README.md'), 'and it was never sent');
});

test('undo shows at once, also if nothing is heard from the server', async (t) => {
  const { watch: _, ...rest } = standIn();
  const { client } = open(t, { wire: { ...rest, watch: () => () => {} } });
  const list = await look(t, client, 'list', { ref: 'node:api' });
  const sent = client.do('trash', { ref: 'node:readme' });
  await sent.done;
  await calm();
  assert.ok(!names(list.now())?.includes('README.md'));
  sent.undo();
  await calm();
  assert.ok(names(list.now())?.includes('README.md'));
});

test('undo leaves alone what somebody else changed since, and says so', async (t) => {
  const wire = standIn();
  const undone: unknown[] = [];
  const { client } = open(t, { wire, onUndone: (one) => undone.push(...one.skipped.map((each) => each.why.why)) });
  const { done, undo } = client.do('write', { ref: 'node:readme', text: 'mine' });
  await done;
  await wire.other('dana', 'write', { ref: 'node:readme', text: 'hers' });
  undo();
  await calm();
  assert.deepEqual(undone, ['changed_since']);
  assert.equal((await wire.run('read', { ref: 'node:readme' })).text, 'hers');
});

test('a long list comes in parts, and stays as long as it was', async (t) => {
  const wire = standIn();
  const { client } = open(t, { wire });
  const list = await look(t, client, 'list', { ref: 'node:archive' });
  assert.equal(names(list.now())?.length, 1000);
  client.more('list', { ref: 'node:archive' });
  await calm();
  assert.equal(names(list.now())?.length, 2000);
  assert.equal(new Set(names(list.now())).size, 2000, 'nothing twice');
  await client.do('trash', { ref: 'node:archive-3' }).done;
  await calm();
  assert.ok((names(list.now())?.length ?? 0) >= 1999);
  assert.ok(!names(list.now())?.includes('IMG_00004.jpg'));
});

test('losing access takes it off the screen and off the device', async (t) => {
  const wire = standIn({ me: 'claude' });
  const { client, keep } = open(t, { wire, me: 'claude' });
  const brief = await look(t, client, 'read', { ref: 'node:brief' });
  assert.match(brief.now().data?.text ?? '', /Launch brief/);
  await wire.other('dana', 'unshare', { ref: 'node:api', user: 'claude' });
  client.state('read', { ref: 'node:brief' });
  wire.plug(false);
  wire.plug(true);
  await calm();
  assert.equal(brief.now().data, undefined);
  assert.ok(brief.now().error instanceof Problem);
  assert.equal(await keep.get(`answer:${keyOf('read', { ref: 'node:brief' })}`), undefined);
});

test('changes to one thing go out one after the other', async (t) => {
  const inner = standIn();
  const order: unknown[] = [];
  let slow = true;
  const wire: Wire = {
    ...inner,
    run: async (op, input, options) => {
      if (op === 'write' && slow) {
        slow = false;
        await settle(40);
      }
      if (op === 'write') order.push((input as { text: string }).text);
      return inner.run(op, input, options);
    },
  };
  const { client } = open(t, { wire });
  const first = client.do('write', { ref: 'node:readme', text: 'first' });
  const second = client.do('write', { ref: 'node:readme', text: 'second' });
  await Promise.all([first.done, second.done]);
  assert.deepEqual(order, ['first', 'second']);
});

test('what goes into something new comes after it, however slow that is', async (t) => {
  const real = standIn();
  let cut = false;
  const wire: Wire = { ...real, run: async (op, input, options) => {
    const { kind, name } = input as { kind?: string; name?: string };
    if (op === 'create' && kind === 'folder') {
      await settle(60);
      if (name === 'cut') { cut = !cut; if (cut) throw new Unreachable(); }
    }
    return real.run(op, input, options);
  } };
  const { client, problems } = open(t, { wire });
  const [a, b, c, d] = ['a', 'b', 'c', 'd'].map((one) => one.repeat(32));
  client.do('create', { in: 'node:api', id: a, name: 'slow', kind: 'folder' });
  client.do('create', { in: `node:${a}`, id: b, name: 'one.md', kind: 'file', text: 'one' });
  await client.do('move', { ref: 'node:readme', to: `node:${a}` }).done;
  assert.deepEqual((await real.run('list', { ref: `node:${a}` })).items.map((one) => one.name), ['one.md', 'README.md']);
  // The folder does not get through at first, and the server is there for the rest.
  client.do('create', { in: 'node:api', id: c, name: 'cut', kind: 'folder' });
  await client.do('create', { in: `node:${c}`, id: d, name: 'two.md', kind: 'file', text: 'two' }).done;
  assert.equal((await real.run('read', { ref: `node:${d}` })).text, 'two');
  assert.deepEqual(problems, []);
});

test('an upload says how far it is', async (t) => {
  const { client } = open(t, { wire: standIn({ wait: 4 }) });
  const seen: (number | undefined)[] = [];
  client.onStatus(() => seen.push(client.onTheWay()[0]?.progress));
  await client.do('create', { in: 'node:api', name: 'map.txt' }, { bytes: new Blob(['x'.repeat(2000)]) }).done;
  assert.deepEqual([...new Set(seen)], [0, 0.2, 0.4, 0.6, 0.8, 1, undefined]);
});

test('the action of a driver shows at once with a guess of its own', async (t) => {
  const wire = standIn({ wait: 20 });
  const { client } = open(t, { wire });
  const query = { ref: 'node:launch', query: { kind: 'event', sort: [{ field: 'start' }] } };
  const events = await look(t, client, 'query', query);
  const { done } = client.do('call', { ref: 'node:launch', action: 'remove', on: 'ev1' }, {
    guess: (op, _, answer) => (op === 'query' ? { ...answer, items: (answer as { items: { id: string }[] }).items.filter((one) => one.id !== 'ev1') } : answer),
  });
  const ids = () => events.now().data?.items.map((one) => one.id);
  assert.deepEqual(ids(), ['ev2', 'ev3']);
  await done;
  await calm();
  assert.deepEqual(ids(), ['ev2', 'ev3']);
});

test('an app for one job marks its own notices and leaves the others', async (t) => {
  const wire = standIn();
  const { client } = open(t, { wire });
  const all = await look(t, client, 'notices', {});
  const items = all.now().data?.items ?? [];
  const kinds = [...new Set(items.filter((one) => !one.seen).map((one) => one.kind))];
  const mine = kinds.find((one) => one !== null);
  assert.ok(mine && kinds.length > 1, `more than one kind is waiting: ${kinds}`);
  const own = await look(t, client, 'notices', { kinds: [mine] });
  assert.ok(own.now().data?.items.every((one) => one.kind === mine));
  const others = () => all.now().data?.items.filter((one) => one.kind !== mine && !one.seen).length;
  const before = others();
  const left = items.filter((one) => one.kind !== mine && !one.seen).length;
  client.do('see_notices', { kinds: [mine] });
  assert.ok(own.now().data?.items.every((one) => one.seen), 'at once');
  assert.equal(others(), before);
  await calm();
  assert.equal(others(), before);
  assert.equal((await wire.run('me', {})).unseen, left);
});

test('a notice that was seen counts at once, and the server agrees', async (t) => {
  const wire = standIn();
  const { client } = open(t, { wire });
  const me = await look(t, client, 'me', {});
  const notices = await look(t, client, 'notices', {});
  const before = me.now().data?.unseen ?? 0;
  const [first] = notices.now().data?.items ?? [];
  assert.ok(before > 1 && first);
  client.do('see_notices', { ids: [first.id] });
  assert.equal(me.now().data?.unseen, before - 1);
  await calm();
  assert.equal(me.now().data?.unseen, before - 1);
  client.do('see_notices', {});
  await calm();
  assert.equal((await wire.run('me', {})).unseen, 0);
  assert.equal(me.now().data?.unseen, 0);
});

test('a choice shows at once, on this device and on the others, and for nobody else', async (t) => {
  const wire = standIn({ wait: 20 });
  const { client } = open(t, { wire });
  const { client: phone } = open(t, { wire });
  const [here, there] = [await look(t, client, 'get_choices', {}), await look(t, phone, 'get_choices', {})];
  const { done } = client.do('set_choices', { values: { contrast: true, 'open/json': 'code' } });
  assert.deepEqual(here.now().data?.values, { contrast: true, 'open/json': 'code' }, 'before the server answered');
  await done;
  await calm();
  assert.deepEqual(there.now().data?.values, { contrast: true, 'open/json': 'code' });
  client.do('set_choices', { values: { contrast: null } });
  assert.deepEqual(here.now().data?.values, { 'open/json': 'code' });
  await calm();
  assert.deepEqual(there.now().data?.values, { 'open/json': 'code' });
  assert.deepEqual(await wire.other('dana', 'get_choices', {}), { values: {}, defaults: {} });
});

test('choices made on two devices without a connection meet, and the later one stays', async (t) => {
  let time = Date.now();
  const now = () => time;
  const wire = standIn({ now });
  // A phone that has its own way to the server, and a clock that is a day off.
  let there = true;
  const tells = new Set<() => void>();
  const apart: Wire = {
    ...wire,
    run: (op, input, how) => (there ? wire.run(op, input, how) : Promise.reject(new Unreachable())),
    online: { get: () => there, subscribe: (tell) => { tells.add(tell); return () => tells.delete(tell); } },
  };
  const keep = memoryKeep();
  const { client } = open(t, { wire, now });
  const away = open(t, { wire: apart, keep, now: () => time - 24 * 3_600_000 });
  await look(t, client, 'get_choices', {});
  const there1 = await look(t, away.client, 'get_choices', {});

  there = false;
  away.client.do('set_choices', { values: { 'pin/a': 1, contrast: true } });
  await calm();
  assert.deepEqual(there1.now().data?.values, { 'pin/a': 1, contrast: true });
  time += 3_600_000;
  await client.do('set_choices', { values: { 'pin/b': 2, contrast: false } }).done;
  time += 3_600_000;
  // The app was closed in between.
  away.stop();
  there = true;
  const again = open(t, { wire: apart, keep, now: () => time - 24 * 3_600_000 });
  const now1 = await look(t, again.client, 'get_choices', {});
  await calm();
  assert.deepEqual(now1.now().data?.values, { 'pin/a': 1, 'pin/b': 2, contrast: false });
  assert.deepEqual(again.problems, []);
});
