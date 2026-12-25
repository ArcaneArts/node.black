// The line to the server, through Rust. It is the browser's, with another way to ask: the page asks
// here, and Rust has the key. Later the sync engine answers in the same place.

import { type Answer, type HttpOptions, httpWire, type Input, type OpId, Problem, type RunOptions, Unreachable, type Wire, type Wrong } from '@node-black/client';
import { Channel, convertFileSrc, invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { hand } from './hand.ts';

/** `Fail` in `src/line/http.rs`. */
export type Fail = { said: Wrong & { message?: string; prove?: boolean } } | { unreachable: string };

export function toError(fail: unknown): Error {
  if (typeof fail === 'object' && fail !== null) {
    if ('said' in fail) {
      const { message, prove, ...wrong } = (fail as Extract<Fail, { said: unknown }>).said;
      return new Problem(wrong as Wrong, message, prove);
    }
    if ('unreachable' in fail) return new Unreachable(String(fail.unreachable));
  }
  return fail instanceof Error ? fail : new Error(String(fail));
}

/** Stands for the server, whose real address only Rust needs. */
const SERVER = 'http://server';

/** Asks Rust as if it were the server. */
export const through: typeof fetch = async (address, init) => {
  const [, door, name] = new URL(String(address), SERVER).pathname.split('/');
  const input = JSON.parse(String(init?.body ?? '{}')) as Record<string, unknown>;
  try {
    return Response.json(await (door === 'auth' ? invoke('auth', { step: name, with: input }) : invoke('run', { op: name, input })));
  } catch (e) {
    const fail = e as Fail;
    if (typeof fail === 'object' && fail !== null && 'said' in fail) return Response.json(fail.said, { status: 400 });
    // What `fetch` does when nobody answers.
    throw new TypeError(toError(e).message);
  }
};

type Socket = ReturnType<NonNullable<HttpOptions['socket']>>;
let lives = 0;

/** The lasting connection, which Rust has open. */
function live(): Socket {
  const id = (lives += 1);
  let state: Socket['readyState'] = WebSocket.CONNECTING;
  const closed = (code: number) => {
    if (state === WebSocket.CLOSED) return;
    state = WebSocket.CLOSED;
    socket.onclose?.call(socket as WebSocket, new CloseEvent('close', { code }));
  };
  const socket: Socket = {
    get readyState() { return state; },
    onopen: null, onmessage: null, onclose: null,
    send: (text) => void invoke('live_say', { id, text: String(text) }),
    close: () => {
      void invoke('live_close', { id });
      closed(1000);
    },
  };
  const heard = new Channel<'open' | { text: string } | { closed: number }>();
  heard.onmessage = (frame) => {
    if (frame === 'open') {
      if (state !== WebSocket.CONNECTING) return;
      state = WebSocket.OPEN;
      socket.onopen?.call(socket as WebSocket, new Event('open'));
    } else if ('text' in frame) socket.onmessage?.call(socket as WebSocket, new MessageEvent('message', { data: frame.text }));
    else closed(frame.closed);
  };
  // After whoever asked for it has said who listens.
  setTimeout(() => void invoke('live_open', { id, heard }).catch(() => closed(1006)));
  return socket;
}

export function shellWire(): Wire {
  const http = httpWire({ base: SERVER, fetch: through, socket: live });
  const sending = new Map<string, (sent: number, all: number) => void>();
  void listen<{ request: string | null; sent: number; all: number }>('sent', ({ payload }) => sending.get(payload.request ?? '')?.(payload.sent, payload.all));

  const upload = async <O extends OpId>(op: O, input: Input<O>, bytes: Blob, { request = crypto.randomUUID(), signal, onProgress }: RunOptions): Promise<Answer<O>> => {
    signal?.throwIfAborted();
    // Half of the way is to Rust, and it is the fast half. So only the other one is shown.
    const handed = await hand(bytes);
    if (onProgress) sending.set(request, onProgress);
    try {
      const answer = await invoke<Answer<O>>('run', { op, input, request, handed });
      signal?.throwIfAborted();
      return answer;
    } catch (e) {
      throw toError(e);
    } finally {
      sending.delete(request);
    }
  };

  return {
    ...http,
    run: (op, input, options = {}) => (options.bytes ? upload(op, input, options.bytes, options) : http.run(op, input, options)),
    // The query is the same, and Rust answers.
    address: (input, options) => http.address(input, options).replace(/^.*\?/, () => `${convertFileSrc('read', 'nbk')}?`),
  };
}
