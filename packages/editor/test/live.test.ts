// The connection of somebody who works with others, with a made-up server.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { EditorState, type TransactionSpec } from '@codemirror/state';
import { EditorView } from '@codemirror/view';
import { Live, type LiveOptions } from '../src/live/live.ts';
import type { Ask, Join, Tell } from '../src/live/say.ts';

const pause = (ms: number) => new Promise((done) => setTimeout(done, ms));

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
    this.say({ type: 'welcome', session: 's', version: 0, revision: 1, text, updates: [], here: [], can_write: true, accepted: 0, ...more });
  }
}

function start(options: Partial<LiveOptions> = {}) {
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
  const line = (at: number) => lines[at] ?? assert.fail(`there are only ${lines.length} connections`);
  return { live, page, lines, line, window, type: (insert: string) => page.dispatch({ changes: { from: page.state.doc.length, insert } }) };
}

test('there is never more than one connection', async () => {
  const { live, line, lines, window } = start();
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
  await pause(30);
  assert.equal(live.now.how, 'live');
  assert.equal(lines.length, 3);
  assert.deepEqual(line(1).said, []);
  live.end();
});

test('a connection that says nothing is given up, and what was typed is sent again', async () => {
  const { live, line, lines, type } = start({ patience: 60 });
  line(0).hears.open();
  line(0).welcome('');
  type('words');
  await pause(50);
  assert.deepEqual(line(0).said.at(-1), { type: 'push', version: 0, changes: [[[0, 'words']]] });
  await pause(100);
  assert.equal(line(0).closed, true);
  assert.equal(lines.length, 2);
  assert.equal(live.now.safe, false);
  // The words had arrived, and only the answer had not.
  line(1).hears.open();
  line(1).welcome(null, { version: 1, updates: [{ client: line(0).said.flatMap((said) => ('client' in said ? [said.client] : []))[0] ?? '', by: 'sam', change: [[0, 'words']] }], accepted: 1 });
  assert.equal(live.now.safe, true);
  await pause(50);
  assert.equal(line(1).said.filter((said) => 'type' in said && said.type === 'push').length, 0);
  live.end();
});

test('closing the page asks only if the words are nowhere else', async () => {
  const asks = (window: EventTarget) => {
    const event = new Event('beforeunload', { cancelable: true });
    window.dispatchEvent(event);
    return event.defaultPrevented;
  };
  for (const works of [true, false]) {
    const kept: (string | null)[] = [];
    const { live, line, type, window } = start({ store: { read: async () => null, write: async (text) => {
      if (!works) throw new Error('another page has it');
      kept.push(text);
    } } });
    assert.equal(asks(window), false);
    line(0).hears.close();
    type('words');
    await pause(450);
    assert.equal(asks(window), !works);
    if (works) assert.match(kept.at(-1) ?? '', /words/);
    live.end();
    assert.equal(asks(window), false);
  }
});
