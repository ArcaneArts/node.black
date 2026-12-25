// The small Rust server from crates/nbk-live, as a program of its own that can
// be killed like one.

import { type ChildProcessWithoutNullStreams, spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import type { Wire } from '../src/live/live.ts';

const PROGRAM = new URL('../../../target/debug/examples/try', import.meta.url).pathname;

interface Answer {
  to?: string;
  say?: unknown;
  file?: string;
  text?: string;
  wrote?: string;
  revision?: number | null;
}

type Hears = { open: () => void; message: (text: string) => void; close: () => void };

export class Server {
  readonly folder = mkdtempSync(join(tmpdir(), 'nbk-live-'));
  private program: ChildProcessWithoutNullStreams;
  private readonly people = new Map<string, Hears>();
  private readonly waiting: ((answer: Answer) => boolean)[] = [];
  private next = 0;

  constructor(text: string) {
    writeFileSync(join(this.folder, 'page@1'), text);
    this.program = this.start();
  }

  private start(): ChildProcessWithoutNullStreams {
    const program = spawn(PROGRAM, [this.folder], { env: { ...process.env, QUIET: '60', MOST: '250', LINGER: '100' } });
    program.stderr.on('data', (data: Buffer) => process.stderr.write(data));
    // Writing to a server that has just been killed is part of this.
    program.stdin.on('error', () => {});
    createInterface({ input: program.stdout }).on('line', (line) => {
      if (program !== this.program) return;
      const answer = JSON.parse(line) as Answer;
      if (answer.to !== undefined) this.people.get(answer.to)?.message(JSON.stringify(answer.say));
      else this.waiting.splice(0, this.waiting.length, ...this.waiting.filter((wait) => !wait(answer)));
    });
    return program;
  }

  private tell(value: unknown): void {
    this.program.stdin.write(`${JSON.stringify(value)}\n`);
  }

  private answer(fits: (answer: Answer) => boolean): Promise<Answer> {
    return new Promise((done) => this.waiting.push((answer) => {
      if (!fits(answer)) return false;
      done(answer);
      return true;
    }));
  }

  /** Lets somebody in. The first thing they say is who they are. */
  connect(name: string, hears: Hears): Wire & { cut: () => void } {
    const seat = `${name}-${this.next++}`;
    let joined = false;
    this.people.set(seat, hears);
    const leave = () => {
      if (!this.people.delete(seat)) return;
      if (joined) this.tell({ leave: seat });
      setTimeout(hears.close);
    };
    return {
      send: (text) => {
        if (!this.people.has(seat)) return;
        const say = JSON.parse(text) as Record<string, unknown>;
        if (joined) return this.tell({ ask: seat, say });
        joined = true;
        this.tell({ ...say, join: seat, node: 'page', name });
      },
      close: leave,
      cut: leave,
    };
  }

  /** Another program saves the file it read as `base`. Null if there is a newer
   * version by now. */
  async write(text: string, by: string, base: number): Promise<number | null> {
    const done = this.answer((answer) => answer.wrote !== undefined);
    this.tell({ write: 'page', text, by, base });
    return (await done).revision ?? null;
  }

  /** The file, with everything that was typed until now. */
  async read(): Promise<{ text: string; revision: number }> {
    const done = this.answer((answer) => answer.file !== undefined);
    this.tell({ settle: 'page' });
    const { text = '', revision } = await done;
    return { text, revision: revision ?? 0 };
  }

  /** Dies in the middle of whatever it does, and starts again. */
  async kill(): Promise<void> {
    const old = this.program;
    const gone = once(old, 'exit');
    old.kill('SIGKILL');
    await gone;
    const all = [...this.people.values()];
    this.people.clear();
    this.program = this.start();
    for (const { close } of all) close();
  }

  stop(): void {
    this.program.kill();
  }
}
