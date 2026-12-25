// The real program, from the outside: starting it, asking it, and looking at
// how much memory it has.

import { type ChildProcess, execFileSync, spawn } from 'node:child_process';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { createInterface } from 'node:readline';

export type Json = null | boolean | number | string | Json[] | { [name: string]: Json };
// Answers are looked into here and there. What they are is in `packages/client`.
// biome-ignore lint: any
export type Answer = any;
export type Input = Record<string, unknown>;

/** A browser opens this many connections to one server, and the rest waits. */
const LANES = 6;

export class Server {
  readonly nbk: string;
  readonly folder: string;
  #running: ChildProcess | undefined;
  base = '';
  /** What it said on the side. */
  trouble: string[] = [];

  constructor(nbk: string, folder: string) {
    [this.nbk, this.folder] = [nbk, folder];
  }

  get pid(): number {
    return this.#running?.pid ?? 0;
  }

  /** Starts it. Gives how long it took until it said where it is. */
  async start(): Promise<number> {
    const began = performance.now();
    const running = spawn(this.nbk, ['serve', '--listen', '127.0.0.1:0', '--folder', this.folder], { stdio: ['ignore', 'pipe', 'pipe'] });
    this.#running = running;
    createInterface(running.stderr).on('line', (line) => this.trouble.push(line));
    for await (const line of createInterface(running.stdout)) {
      const found = /http:\/\/\S+/.exec(line);
      if (!found) continue;
      // By number, because a name has to be looked up each time.
      this.base = found[0].replace('localhost', '127.0.0.1');
      running.stdout.resume();
      return performance.now() - began;
    }
    throw new Error(`nbk ended before it said anything: ${this.trouble.join('\n')}`);
  }

  async stop(): Promise<void> {
    const running = this.#running;
    if (!running || running.exitCode !== null) return;
    const ended = new Promise((done) => running.once('exit', done));
    running.kill('SIGTERM');
    const patience = setTimeout(() => running.kill('SIGKILL'), 60_000);
    await ended;
    clearTimeout(patience);
  }

  #ps(what: string): string {
    return execFileSync('ps', ['-o', `${what}=`, '-p', String(this.pid)], { encoding: 'utf8' }).trim();
  }

  /** What it has in memory, in megabytes. */
  memory(): number {
    return Math.round(Number(this.#ps('rss')) / 1024);
  }

  /** How long it has kept a processor busy, in seconds. */
  worked(): number {
    const [seconds = 0, minutes = 0, hours = 0] = this.#ps('time').split(/[:-]/).map(Number).reverse();
    return seconds + 60 * minutes + 3600 * hours;
  }

  /** Waits until it has nothing left to do by itself. Gives the seconds. */
  async rest(most = 3600): Promise<number> {
    const began = performance.now();
    let before = this.worked();
    for (let quiet = 0; quiet < 3 && performance.now() - began < most * 1000; ) {
      await sleep(2000);
      const now = this.worked();
      quiet = now - before <= 0.1 ? quiet + 1 : 0;
      before = now;
    }
    return Math.round((performance.now() - began) / 1000);
  }
}

export const sleep = (ms: number): Promise<void> => new Promise((done) => setTimeout(done, ms));

/** Somebody who is signed in. */
export class Person {
  readonly server: Server;
  readonly handle: string;
  readonly key: string;

  private constructor(server: Server, handle: string, key: string) {
    [this.server, this.handle, this.key] = [server, handle, key];
  }

  /** With the code that the demo made for them. It works once here, because this is
   * no demo any more, so the key is kept beside it for the next time. */
  static async enter(server: Server, handle: string): Promise<Person> {
    const at = join(server.folder, 'speed-keys.json');
    const keys = (existsSync(at) ? JSON.parse(readFileSync(at, 'utf8')) : {}) as Record<string, string>;
    const kept = keys[handle];
    if (kept) return new Person(server, handle, kept);
    const demo = JSON.parse(readFileSync(join(server.folder, 'demo.json'), 'utf8')) as { filled?: { codes?: Record<string, string> } };
    const code = demo.filled?.codes?.[handle];
    if (!code) throw new Error(`the demo has no code for ${handle}. Make it again`);
    const got = await fetch(`${server.base}/auth/code`, {
      method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ code, app: 'speed' }),
    });
    const said = (await got.json()) as { key?: string; message?: string };
    if (!said.key) throw new Error(`${handle} cannot sign in: ${said.message}`);
    writeFileSync(at, JSON.stringify({ ...keys, [handle]: said.key }));
    return new Person(server, handle, said.key);
  }

  async ask(op: string, input: Input = {}): Promise<Answer> {
    const got = await fetch(`${this.server.base}/v1/${op}`, {
      method: 'POST', headers: { 'content-type': 'application/json', authorization: `Bearer ${this.key}` }, body: JSON.stringify(input),
    });
    const said = (await got.json()) as Answer;
    if (!got.ok) throw new Error(`${op} ${JSON.stringify(input).slice(0, 200)}: ${JSON.stringify(said).slice(0, 300)}`);
    return said;
  }

  /** What a screen does when it opens: all of these, as many at once as a
   * browser allows. */
  async screen(asks: readonly (readonly [op: string, input?: Input])[]): Promise<Answer[]> {
    const out: Answer[] = [];
    let next = 0;
    const lane = async () => {
      for (let n = next++; n < asks.length; n = next++) {
        const [op, input] = asks[n] as readonly [string, Input?];
        out[n] = await this.ask(op, input);
      }
    };
    await Promise.all(Array.from({ length: LANES }, lane));
    return out;
  }

  /** Every page of a list. */
  async all(op: string, input: Input, each?: (page: Answer) => void): Promise<number> {
    let [after, count] = [undefined as string | undefined, 0];
    do {
      const page = await this.ask(op, { ...input, ...(after !== undefined && { after }) });
      each?.(page);
      count += page.items.length;
      after = page.next ?? undefined;
    } while (after !== undefined);
    return count;
  }

  async watch(on?: string[]): Promise<Watch> {
    return Watch.open(this, on);
  }
}

/** Somebody's browser that hears what changes. */
export class Watch {
  #waiting = new Set<{ is: (event: Answer) => boolean; heard: (at: number) => void }>();
  readonly #socket: WebSocket;
  heard = 0;

  private constructor(socket: WebSocket) {
    this.#socket = socket;
  }

  static async open(person: Person, on?: string[]): Promise<Watch> {
    const address = `${person.server.base.replace('http', 'ws')}/v1/live`;
    // Node takes headers here, which no browser does.
    const socket = new WebSocket(address, { headers: { authorization: `Bearer ${person.key}` } } as never);
    const watch = new Watch(socket);
    await new Promise<void>((ready, wrong) => {
      socket.onerror = () => wrong(new Error(`${person.handle} cannot listen`));
      socket.onopen = () => socket.send(JSON.stringify({ id: 1, op: 'watch', ...(on && { on }) }));
      socket.onmessage = ({ data }) => {
        const now = performance.now();
        const said = JSON.parse(String(data)) as Answer;
        if (said.ok) ready();
        if (said.error) wrong(new Error(JSON.stringify(said.error)));
        if (!said.event) return;
        watch.heard += 1;
        for (const one of watch.#waiting) {
          if (!one.is(said.event)) continue;
          watch.#waiting.delete(one);
          one.heard(now);
        }
      };
    });
    return watch;
  }

  /** When the next event of this sort is here. */
  next(is: (event: Answer) => boolean, most = 60_000): Promise<number> {
    return new Promise((heard, wrong) => {
      const one = { is, heard: (at: number) => { clearTimeout(patience); heard(at); } };
      const patience = setTimeout(() => { this.#waiting.delete(one); wrong(new Error(`nothing was heard for ${most / 1000} s`)); }, most);
      this.#waiting.add(one);
    });
  }

  close(): void {
    this.#socket.close();
  }
}
