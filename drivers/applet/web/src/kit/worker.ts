// Where the code of an app runs in a browser: a worker inside the locked frame.
// A worker has no page. So there is nothing to put a link, a picture or a form
// in, no window to send somewhere else, and none of the ways around a content
// policy that need one, such as a hint to look up a name or a call between two
// browsers. What is left could fetch something, and the policy of the frame,
// which holds in here too, forbids all of it.
//
// `lock` is a second lock on the same door.

import { type Answer, type Made, type Outside, type Person, Refused, start } from './kit.ts';

/** What the frame says to the worker. */
export type ToWorker =
  | { t: 'begin'; people: readonly Person[]; me: string }
  | { t: 'press'; fn: string; given: readonly unknown[]; id: number }
  | { t: 'answer'; id: number; answer: Answer };
/** What the worker says. Whoever hears it trusts none of it. */
export type FromWorker =
  | { t: 'tree'; tree: unknown }
  | { t: 'look'; id: number; place: string; what: string; input: unknown }
  | { t: 'forget'; id: number }
  | { t: 'act'; id: number; place: string; action: string; input: unknown; on: unknown }
  | { t: 'pressed'; id: number; gave: unknown }
  | { t: 'say'; text: string }
  | { t: 'broke'; why: string };

/** What the language itself brings, and the few things around it that an app
 * needs. Everything else a worker has is taken away before the app begins. */
const KEPT = new Set([
  'Object', 'Function', 'Array', 'Number', 'parseFloat', 'parseInt', 'Infinity', 'NaN', 'undefined', 'Boolean', 'String', 'Symbol', 'Date', 'Promise', 'RegExp', 'Error', 'AggregateError', 'EvalError', 'RangeError', 'ReferenceError', 'SyntaxError', 'TypeError', 'URIError', 'SuppressedError', 'globalThis', 'JSON', 'Math', 'Intl', 'Iterator',
  'ArrayBuffer', 'Uint8Array', 'Int8Array', 'Uint16Array', 'Int16Array', 'Uint32Array', 'Int32Array', 'Float16Array', 'Float32Array', 'Float64Array', 'Uint8ClampedArray', 'BigUint64Array', 'BigInt64Array', 'DataView', 'Map', 'BigInt', 'Set', 'WeakMap', 'WeakSet', 'WeakRef', 'FinalizationRegistry', 'Proxy', 'Reflect',
  'decodeURI', 'decodeURIComponent', 'encodeURI', 'encodeURIComponent', 'escape', 'unescape', 'eval', 'isFinite', 'isNaN', 'console', 'setTimeout', 'clearTimeout', 'setInterval', 'clearInterval', 'queueMicrotask', 'structuredClone', 'self', 'constructor',
  'hasOwnProperty', 'isPrototypeOf', 'propertyIsEnumerable', 'toLocaleString', 'toString', 'valueOf', '__proto__', '__defineGetter__', '__defineSetter__', '__lookupGetter__', '__lookupSetter__',
]);

function lock(scope: object): void {
  for (let on: object | null = scope; on && on !== Object.prototype; on = Object.getPrototypeOf(on) as object | null) {
    for (const name of Reflect.ownKeys(on)) {
      if (typeof name === 'symbol' || KEPT.has(name)) continue;
      // What cannot be taken away is covered, and the policy holds either way.
      if (!Reflect.deleteProperty(on, name)) Reflect.defineProperty(scope, name, { value: undefined });
    }
  }
}

/** Called by the code that follows this in the same worker. `line` is where the
 * app begins in it, to say on which line of the app something went wrong. */
export function run(made: Made, line: number): void {
  const scope = self as unknown as { postMessage: (it: FromWorker) => void; addEventListener: (name: 'message', hear: (e: MessageEvent<ToWorker>) => void) => void };
  const send = scope.postMessage.bind(scope);
  const waits = new Map<number, (answer: Answer) => void>();
  let next = 0;
  let page: ReturnType<typeof start> = null;
  const broke = (error: Error) => send({ t: 'broke', why: whereIn(error, line) });
  const failed = (e: unknown) => (e instanceof Refused ? send({ t: 'say', text: e.message }) : broke(e instanceof Error ? e : new Error(String(e))));
  const wait = <T,>(ask: (id: number) => FromWorker, tell: (answer: Answer) => T): number => {
    const id = next++;
    waits.set(id, tell);
    send(ask(id));
    return id;
  };

  scope.addEventListener('message', ({ data }) => {
    if (data.t === 'answer') return waits.get(data.id)?.(data.answer);
    if (data.t === 'press') {
      const { id } = data;
      void (async () => {
        let gave: unknown;
        try {
          gave = await page?.call(data.fn, data.given);
        } catch (e) {
          failed(e);
        }
        // Only a form waits for something: what is wrong, by field.
        send({ t: 'pressed', id, gave: typeof gave === 'object' && gave !== null ? Object.fromEntries(Object.entries(gave).filter(([, one]) => typeof one === 'string')) : undefined });
      })();
      return;
    }
    const outside: Outside = {
      people: data.people, me: data.me,
      look: (place, what, input, tell) => {
        const id = wait((id) => ({ t: 'look', id, place, what, input: plain(input) }), tell);
        return () => {
          waits.delete(id);
          send({ t: 'forget', id });
        };
      },
      act: (place, action, input, on) => new Promise((done, not) => {
        const id = wait((id) => ({ t: 'act', id, place, action, input: plain(input), on }), (answer) => {
          waits.delete(id);
          if (answer.error === undefined) done(answer.ok);
          else not(new Refused(answer.error));
        });
      }),
      say: (text) => send({ t: 'say', text }),
    };
    page = start(made, outside, (tree) => send({ t: 'tree', tree }), broke);
  });
  addEventListener('unhandledrejection', (e) => { e.preventDefault(); failed(e.reason); });
  lock(scope);
}

/** Only what JSON can say. A message could carry more, and nobody needs it. */
const plain = (value: unknown): unknown => (value === undefined ? undefined : JSON.parse(JSON.stringify(value)));

/** What went wrong, and on which line of the app. */
export function whereIn(error: Error, first: number): string {
  const why = `${error.name === 'Error' ? '' : `${error.name}: `}${error.message}`;
  // Chrome and Safari write `:12:5)`, Firefox `:12:5` at the end.
  const lines = [...(error.stack ?? '').matchAll(/:(\d+):\d+\)?$/gm)].map((one) => Number(one[1]) - first + 1);
  const line = lines.find((one) => one > 0);
  return line === undefined ? why : `Line ${line}: ${why}`;
}
