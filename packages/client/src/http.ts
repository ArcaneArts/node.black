// The real thing behind `Wire`, for a browser: every operation over HTTP.

import { type Answer, type Input, OPERATIONS, type OpId, type Wrong } from './generated.ts';
import { Problem, type RunOptions, Unreachable, type Wire } from './wire.ts';

export interface HttpOptions {
  /** Where the server is. Left out, where the page came from. */
  base?: string | undefined;
  /** Somebody to act as, for an Admin of everything. */
  actAs?: string | undefined;
  /** How to ask. For tests, which have no browser to keep a cookie. */
  fetch?: typeof fetch | undefined;
  /** How often to look for changes, in milliseconds. */
  every?: number | undefined;
}

/** Contents above this size are sent in parts, and go on after a break. */
const LARGE = 4 << 20;
/** How large a part gets at most. */
const PART = 64 << 20;
/** How long a part should take, so that a break costs little. */
const PACE = 2_000;
/** How long an upload keeps trying without getting anywhere. */
const PATIENCE = 120_000;

const wait = (ms: number, signal?: AbortSignal) =>
  new Promise<void>((resolve, reject) => {
    const stop = () => (clearTimeout(timer), reject(signal?.reason));
    const timer = setTimeout(() => (signal?.removeEventListener('abort', stop), resolve()), ms);
    if (signal?.aborted) stop();
    else signal?.addEventListener('abort', stop, { once: true });
  });

/** An address with the input of an operation in it. Several of something repeat
 * the name, and anything with parts is JSON. */
export function query(input: object): string {
  const out = new URLSearchParams();
  const text = (value: unknown) => (typeof value === 'object' ? JSON.stringify(value) : String(value));
  for (const [name, value] of Object.entries(input)) {
    if (value === undefined || value === null) continue;
    for (const one of Array.isArray(value) ? value : [value]) out.append(name, text(one));
  }
  return out.toString();
}

/** Asks the server once. Gives its answer if it is a good one, and otherwise
 * fails the way a `Wire` does. */
export async function ask(send: typeof fetch, address: string, init: RequestInit): Promise<Response> {
  let got: Response;
  try {
    got = await send(address, { credentials: 'same-origin', ...init });
  } catch (e) {
    if (init.signal?.aborted) throw e;
    throw new Unreachable();
  }
  if (got.ok) return got;
  const said = (await got.json().catch(() => undefined)) as (Wrong & { prove?: boolean }) | undefined;
  if (said && typeof said === 'object' && 'error' in said) {
    const { prove, ...wrong } = said;
    throw new Problem(wrong, undefined, prove === true);
  }
  // Not from us, but from something in between that cannot reach us.
  if ([502, 503, 504].includes(got.status)) throw new Unreachable();
  throw new Problem({ error: 'broken', why: `the server answered ${got.status}` });
}

export function httpWire(options: HttpOptions = {}): Wire {
  const base = options.base ?? '';
  const send: typeof fetch = options.fetch ?? ((...all) => fetch(...all));
  const every = options.every ?? 5_000;
  const beside = options.actAs === undefined ? {} : { act_as: options.actAs };

  // Whether there is an answer. Any answer counts, also a no.
  let there = true;
  const told = new Set<() => void>();
  const reached = (now: boolean) => {
    if (there === now) return;
    there = now;
    for (const tell of told) tell();
  };
  async function to(path: string, init: RequestInit): Promise<Response> {
    try {
      const got = await ask(send, base + path, init);
      reached(true);
      return got;
    } catch (e) {
      if (e instanceof Unreachable) reached(false);
      if (e instanceof Problem) reached(true);
      throw e;
    }
  }

  const run: Wire['run'] = async <O extends OpId>(op: O, input: Input<O>, { request, bytes, signal, onProgress }: RunOptions = {}) => {
    const all = { ...input, ...beside, request };
    if (bytes === undefined || OPERATIONS[op].body !== 'bytes_in') {
      const got = await to(`/v1/${op}`, { method: 'POST', body: JSON.stringify(all), signal: signal ?? null });
      return (await got.json()) as Answer<O>;
    }
    const path = `/v1/${op}?${query(all)}`;
    if (bytes.size > LARGE) return (await inParts(path, bytes, signal, onProgress)) as Answer<O>;
    // Without a type of its own, a browser would add one.
    const got = await to(path, { method: 'POST', body: bytes, signal: signal ?? null });
    onProgress?.(bytes.size, bytes.size);
    return (await got.json()) as Answer<O>;
  };

  /** Sends something large. If the connection breaks, it asks how far it got
   * and goes on from there. */
  async function inParts(path: string, bytes: Blob, signal?: AbortSignal, onProgress?: RunOptions['onProgress']): Promise<unknown> {
    const first = await to(path, { method: 'POST', headers: { 'upload-complete': '?0', 'upload-length': String(bytes.size) }, signal: signal ?? null });
    const place = first.headers.get('location');
    if (!place) throw new Problem({ error: 'broken', why: 'the server did not say where to send the rest' });
    let [at, size, since, again] = [0, LARGE, Date.now(), 500];
    onProgress?.(0, bytes.size);
    try {
      for (;;) {
        const end = Math.min(at + size, bytes.size);
        const last = end === bytes.size;
        const started = Date.now();
        try {
          const headers = { 'content-type': 'application/partial-upload', 'upload-offset': String(at), 'upload-complete': last ? '?1' : '?0' };
          const got = await to(place, { method: 'PATCH', headers, body: bytes.slice(at, end), signal: signal ?? null });
          onProgress?.(end, bytes.size);
          if (last) return await got.json();
          at = end;
          [since, again] = [Date.now(), 500];
          size = Math.min(PART, Math.max(1 << 20, Math.round((size * PACE) / Math.max(Date.now() - started, 50))));
        } catch (e) {
          if (!(e instanceof Unreachable) || Date.now() - since > PATIENCE) throw e;
          await wait(again, signal);
          again = Math.min(again * 2, 10_000);
          const got = await to(place, { method: 'HEAD', signal: signal ?? null }).catch((e: unknown) => {
            if (e instanceof Unreachable) return undefined;
            throw e;
          });
          const kept = Number(got?.headers.get('upload-offset') ?? at);
          if (kept !== at) since = Date.now();
          at = kept;
          size = 1 << 20;
        }
      }
    } catch (e) {
      // Nobody will go on with it. If this does not arrive either, the server
      // throws it away by itself after a while.
      send(base + place, { method: 'DELETE', credentials: 'same-origin' }).catch(() => {});
      throw e;
    }
  }

  return {
    run,
    address: (input, { download } = {}) => `${base}/v1/read?${query({ ...input, ...beside, download: download || undefined })}`,

    // There is no lasting connection yet. So this looks every few seconds
    // whether anything has happened, and says `behind` if so.
    watch(input, hear) {
      // Who is there and what is typed only come over a lasting connection.
      if (input.on !== undefined && input.on.length > 0) return () => {};
      const stop = new AbortController();
      const { signal } = stop;
      const page = globalThis.document as Document | undefined;
      let after = input.after === undefined || input.after === null ? undefined : String(input.after);
      let looking = false;
      const look = async (sure: boolean) => {
        if (looking || signal.aborted || (page?.hidden && !sure)) return;
        looking = true;
        const was = there;
        try {
          if (after === undefined) {
            const [newest] = (await run('activity', { limit: 1 }, { signal })).items;
            after = String(newest?.change ?? 0);
          }
          const { items, next } = await run('changes', { after, limit: 100 }, { signal });
          // Further behind than one page is behind as well.
          if (items.length >= 100) after = undefined;
          else after = next ?? after;
          if (!signal.aborted && (items.length > 0 || sure || !was)) hear({ type: 'behind' });
        } catch {
          // Whoever is signed out or offline hears so from what they do.
        } finally {
          looking = false;
        }
      };
      const timer = setInterval(() => look(false), every);
      const back = () => page?.hidden !== true && look(true);
      globalThis.addEventListener?.('focus', back, { signal });
      globalThis.addEventListener?.('online', back, { signal });
      globalThis.addEventListener?.('offline', () => reached(false), { signal });
      page?.addEventListener('visibilitychange', back, { signal });
      void look(false);
      return () => {
        clearInterval(timer);
        stop.abort();
      };
    },

    online: {
      get: () => there,
      subscribe(tell) {
        told.add(tell);
        return () => told.delete(tell);
      },
    },
  };
}
