// The connection of somebody who works with others, with a made-up server.
import assert from 'node:assert/strict';
import { test, type TestContext } from 'node:test';
import { EditorState, type TransactionSpec } from '@codemirror/state';
import { EditorView } from '@codemirror/view';
import { guestsIn } from '../src/live/guests.ts';
import { Live, type LiveOptions } from '../src/live/live.ts';
import type { Ask, Join, Tell } from '../src/live/say.ts';

/** Lets time pass, without waiting for it. What was promised happens in between. */
async function pass(t: TestContext, ms: number): Promise<void> {
  for (let gone = 0; gone < ms; gone += 5) {
    t.mock.timers.tick(5);
    await new Promise((done) => setImmediate(done));
  }
}

/** Every connection somebody made, and what they said on it. */
class Line {
  readonly said: (Join | Ask)[] = [];
  closed = false;
  readonly hears: Parameters<LiveOptions['connect']>[0];
  constructor(hears: Line['hears']) {
    this.hears = hears;
  }
  say(tell: Tell): void {
    this.hears.message(JSON.stringify(tell));
  }
  welcome(text: string | null, more: Partial<Extract<Tell, { type: 'welcome' }>> = {}): void {
    this.say({ type: 'welcome', client: 'sam/a', session: 's', version: 0, revision: 1, text, updates: [], here: [], can_write: true, accepted: 0, ...more });
  }
}

function start(t: TestContext, options: Partial<LiveOptions> = {}) {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const lines: Line[] = [];
  const window = new EventTarget();
  Object.assign(globalThis, { addEventListener: window.addEventListener.bind(window), removeEventListener: window.removeEventListener.bind(window) });
  const live = new Live({
    waits: [5],
    connect: (hears) => {
      const line = new Line(hears);
      lines.push(line);
      return {
        send: (text) => line.said.push(JSON.parse(text) as Join | Ask),
        close: () => {
          if (line.closed) return;
          line.closed = true;
          setTimeout(hears.close);
        },
      };
    },
    ...options,
  });
  const { text, extension } = live.start('', null);
  const page = {
    state: EditorState.create({ doc: text, extensions: extension }),
    dispatch(spec: TransactionSpec) {
      const tr = this.state.update(spec);
      const startState = this.state;
      this.state = tr.state;
      const update = { docChanged: tr.docChanged, selectionSet: false, focusChanged: false, state: tr.state, startState, transactions: [tr] };
      for (const hear of this.state.facet(EditorView.updateListener)) hear(update as unknown as Parameters<typeof hear>[0]);
    },
  };
  live.attach(page);
  // Also if the test fails. It would connect again and again.
  t.after(() => live.end());
  const line = (at: number) => lines[at] ?? assert.fail(`there are only ${lines.length} connections`);
  return { live, page, lines, line, window, type: (insert: string) => page.dispatch({ changes: { from: page.state.doc.length, insert } }) };
}

test('there is never more than one connection', async (t) => {
  const { live, line, lines, window } = start(t);
  line(0).hears.close();
  window.dispatchEvent(new Event('online'));
  // It is still connecting, and the browser says it once more.
  window.dispatchEvent(new Event('online'));
  assert.equal(lines.length, 3);
  assert.equal(line(1).closed, true);
  line(1).hears.open();
  line(1).welcome('from an old connection');
  line(2).hears.open();
  line(2).welcome('hello');
  await pass(t, 30);
  assert.equal(live.now.how, 'live');
  assert.equal(lines.length, 3);
  assert.deepEqual(line(1).said, []);
  live.end();
});

test('a connection that says nothing is given up, and what was typed is sent again', async (t) => {
  const { live, line, lines, type } = start(t, { patience: 60 });
  line(0).hears.open();
  line(0).welcome('');
  type('words');
  await pass(t, 50);
  assert.deepEqual(line(0).said.at(-1), { type: 'push', version: 0, changes: [[[0, 'words']]] });
  await pass(t, 100);
  assert.equal(line(0).closed, true);
  assert.equal(lines.length, 2);
  assert.equal(live.now.safe, false);
  // The words had arrived, and only the answer had not.
  line(1).hears.open();
  line(1).welcome(null, { version: 1, updates: [{ client: 'sam/a', by: 'sam', change: [[0, 'words']] }], accepted: 1 });
  assert.equal(live.now.safe, true);
  await pass(t, 50);
  assert.equal(line(1).said.filter((said) => 'type' in said && said.type === 'push').length, 0);
  live.end();
});

for (const works of [true, false]) test(`closing the page ${works ? 'asks nothing when this device has the words' : 'asks when the words are nowhere else'}`, async (t) => {
  const asks = (window: EventTarget) => {
    const event = new Event('beforeunload', { cancelable: true });
    window.dispatchEvent(event);
    return event.defaultPrevented;
  };
  const kept: (string | null)[] = [];
  const { live, line, type, window } = start(t, { store: { read: async () => null, write: async (text) => {
    if (!works) throw new Error('another page has it');
    kept.push(text);
  } } });
  assert.equal(asks(window), false);
  line(0).hears.close();
  type('words');
  await pass(t, 450);
  assert.equal(asks(window), !works);
  if (works) assert.match(kept.at(-1) ?? '', /words/);
  live.end();
  assert.equal(asks(window), false);
});

test('somebody who uses the name of this editor does not answer for it', async (t) => {
  const { live, line, page, type } = start(t);
  line(0).hears.open();
  line(0).welcome('one');
  type(' word');
  await pass(t, 50);
  const own = line(0).said.flatMap((said) => ('client' in said ? [said.client] : []))[0] ?? '';
  line(0).say({ type: 'updates', version: 0, updates: [{ client: `eve/${own}`, by: 'eve', change: [[0, 'Eve, '], 3] }] });
  assert.equal(live.now.safe, false);
  line(0).say({ type: 'updates', version: 1, updates: [{ client: 'sam/a', by: 'sam', change: [8, [0, ' word']] }] });
  assert.equal(live.now.safe, true);
  assert.equal(page.state.doc.toString(), 'Eve, one word');
});

test('the cursor of others goes along with what they type, and stays in front of what somebody else does', async (t) => {
  const { line, page, type } = start(t);
  line(0).hears.open();
  const guest = (client: string, at: number) => ({ client, who: { id: client, name: client }, ranges: [[at, at] as [number, number]] });
  line(0).welcome('one two', { here: [guest('sam/a', 0), guest('lee', 3), guest('kim', 3)] });
  const places = () => Object.fromEntries(guestsIn(page.state).map(({ client, ranges }) => [client, ranges[0]?.[1]]));
  assert.deepEqual(places(), { lee: 3, kim: 3 });
  const update = (client: string, change: (number | (number | string)[])[]) => ({ client, by: client, change });
  // Several at once, and between them something that was typed here and is on its way.
  type('!');
  line(0).say({ type: 'updates', version: 0, updates: [update('lee', [3, [0, ' and'], 4]), update('lee', [7, [0, ' a half'], 4]), update('kim', [[0, '> '], 18])] });
  assert.equal(page.state.doc.toString(), '> one and a half two!');
  assert.deepEqual(places(), { lee: 16, kim: 5 });
});

test('after it had to start again, everything that was not taken is one change', async (t) => {
  const { line, page, type } = start(t);
  line(0).hears.open();
  line(0).welcome('one');
  type(' two');
  await pass(t, 60);
  type(' three');
  const pushes = () => line(0).said.filter((one) => 'type' in one && one.type === 'push') as Extract<Ask, { type: 'push' }>[];
  assert.equal(pushes().length, 1);
  // The server refuses it and gives the text again, as it is by now.
  line(0).welcome('one.', { version: 7 });
  await pass(t, 60);
  assert.equal(page.state.doc.toString(), 'one. two three');
  assert.equal(pushes().length, 2);
  assert.equal(pushes()[1]?.changes.length, 1);
  assert.deepEqual(pushes()[1]?.changes, [[4, [0, ' two three']]]);
});
