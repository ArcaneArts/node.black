// Working on one text with others. Keeps the connection, sends what is typed,
// and goes on without a connection for as long as it takes.

import type { EditorState, Extension, TransactionSpec } from '@codemirror/state';
import { EditorView } from '@codemirror/view';
import type { Store } from './alone.ts';
import { guests, setGuests } from './guests.ts';
import type { Ask, Guest, Join, Place, Tell, Why } from './say.ts';
import { fresh, type Kept, keep, restart, shared, type Shared, sharing, take, toSend, unkeep } from './text.ts';

/** One connection. The app makes it, such as from a WebSocket. */
export interface Wire {
  send: (text: string) => void;
  close: () => void;
}

export interface LiveOptions {
  /** Connects. `hears` is told when the connection is there, what comes in, and
   * when it is gone. */
  connect: (hears: { open: () => void; message: (text: string) => void; close: () => void }) => Wire;
  /** Keeps what is not confirmed yet on this device, for when the page closes
   * without a connection. */
  store?: Pick<Store, 'read' | 'write'>;
  /** How long to wait before connecting again, longer each time. */
  waits?: readonly number[];
  /** How long the server may take to answer before the connection counts as
   * dead. Twice as long after every time it did not. */
  patience?: number;
  /** Something in `now` is different. */
  onNow?: (now: LiveNow) => void;
}

export interface LiveNow {
  /** `away` is without a connection. Typing goes on, and is sent later. */
  how: 'joining' | 'live' | 'away' | 'over';
  /** Why it is over. */
  why?: Why;
  canWrite: boolean;
  /** Whether everything typed here is safe on the server. */
  safe: boolean;
  /** Whether everything is in the file. */
  saved: boolean;
  /** Why the server cannot save just now. Nothing is lost. */
  trouble?: string;
  /** Everybody else. */
  others: readonly Guest[];
}

/** What it needs of an editor. */
export interface Page {
  readonly state: EditorState;
  dispatch: (spec: TransactionSpec) => void;
}

const WAITS = [300, 1000, 2000, 5000, 10_000, 30_000];

export class Live {
  now: LiveNow = { how: 'joining', canWrite: true, safe: true, saved: true, others: [] };
  private readonly options: LiveOptions;
  private page: Page | null = null;
  private wire: Wire | null = null;
  /** Closes the connection, or the attempt to make one, and listens no more. */
  private drop = () => {};
  /** Welcomed on this connection. */
  private ready = false;
  private waiting = false;
  private answer: ReturnType<typeof setTimeout> | undefined;
  private unanswered = 0;
  private tries = 0;
  private savedTo = 0;
  private again: ReturnType<typeof setTimeout> | undefined;
  private pushing: ReturnType<typeof setTimeout> | undefined;
  private moving: ReturnType<typeof setTimeout> | undefined;
  private storing: ReturnType<typeof setTimeout> | undefined;
  /** Whether this device keeps what the server does not have yet. */
  private keeps = false;
  private told = '';
  private ended = false;

  constructor(options: LiveOptions) {
    this.options = options;
  }

  /** The text to open the page with: the one from this device if something in it
   * never reached the server, and otherwise `text`. `kept` is what the store has. */
  start(text: string, kept: string | null = null): { text: string; extension: Extension } {
    const found = kept ? unkeep(JSON.parse(kept) as Kept) : { state: fresh(text), text };
    return { text: found.text, extension: this.extension(found.state) };
  }

  private extension(start: Shared): Extension {
    return [
      sharing(start),
      guests,
      EditorView.updateListener.of((update) => {
        if (update.docChanged) this.changed();
        if (update.docChanged || update.selectionSet || update.focusChanged) this.moved();
      }),
    ];
  }

  /** Begins, once the page is there. */
  attach(page: Page): void {
    this.page = page;
    if (typeof addEventListener === 'function') {
      addEventListener('online', this.hurry);
      addEventListener('pagehide', this.storeNow);
      addEventListener('beforeunload', this.leaving);
    }
    this.changed();
    this.connect();
  }

  /** Lets go of the page. What was not sent yet stays on this device. */
  end(): void {
    this.storeNow();
    this.ended = true;
    if (typeof removeEventListener === 'function') {
      removeEventListener('online', this.hurry);
      removeEventListener('pagehide', this.storeNow);
      removeEventListener('beforeunload', this.leaving);
    }
    for (const timer of [this.again, this.pushing, this.moving, this.storing, this.answer]) clearTimeout(timer);
    this.drop();
    this.wire = null;
    this.page = null;
  }

  private get state(): Shared | null {
    return this.page?.state.field(shared, false) ?? null;
  }

  private readonly hurry = () => {
    if (this.now.how !== 'away') return;
    clearTimeout(this.again);
    this.tries = 0;
    this.connect();
  };

  private connect(): void {
    if (this.ended) return;
    // Never two at once. The server would take them for two people.
    clearTimeout(this.again);
    this.drop();
    let here = true;
    const wire = this.options.connect({
      open: () => {
        const { state } = this;
        if (!here || !state) return;
        const join: Join = { client: state.client, version: state.version, ...(state.session ? { session: state.session } : {}) };
        wire.send(JSON.stringify(join));
      },
      message: (text) => {
        if (here) this.hear(JSON.parse(text) as Tell, wire);
      },
      close: () => {
        if (!here) return;
        here = false;
        this.gone();
      },
    });
    this.wire = wire;
    this.drop = () => {
      if (!here) return;
      here = false;
      wire.close();
    };
    this.expect();
  }

  /** Some connections die without a word, such as when a laptop sleeps. */
  private expect(): void {
    clearTimeout(this.answer);
    this.answer = setTimeout(() => {
      this.unanswered += 1;
      this.drop();
      this.gone();
    }, (this.options.patience ?? 20_000) * 2 ** Math.min(this.unanswered, 6));
  }

  private answered(): void {
    clearTimeout(this.answer);
    this.waiting = false;
  }

  /** The connection is gone. Tries again, less often the longer it takes. */
  private gone(): void {
    this.wire = null;
    this.ready = false;
    this.answered();
    if (this.ended || this.now.how === 'over') return;
    this.page?.dispatch({ effects: setGuests.of([]) });
    this.tell({ how: 'away', others: [] });
    const waits = this.options.waits ?? WAITS;
    const wait = waits[Math.min(this.tries++, waits.length - 1)] ?? 30_000;
    this.again = setTimeout(() => this.connect(), wait * (0.7 + Math.random() * 0.6));
  }

  private hear(tell: Tell, wire: Wire): void {
    const { page, state } = this;
    if (!page || !state) return;
    switch (tell.type) {
      case 'welcome':
        this.tries = 0;
        this.answered();
        page.dispatch(tell.text === null ? take({ ...state, knownAs: tell.client }, tell.updates) : restart({ ...state, knownAs: tell.client }, { ...tell, text: tell.text }));
        this.ready = true;
        this.savedTo = 0;
        this.tell({ how: 'live', canWrite: tell.can_write });
        this.show(tell.here);
        this.push();
        this.moved();
        break;
      case 'updates':
        // Something is missing in between, so start again from the text.
        if (tell.version !== state.version) return wire.close();
        page.dispatch(take(state, tell.updates));
        if (tell.updates.some(({ client }) => client === state.knownAs)) {
          this.unanswered = 0;
          this.answered();
        }
        this.push();
        break;
      case 'saved':
        this.savedTo = tell.version;
        this.tell({ saved: tell.version >= state.version });
        delete this.now.trouble;
        break;
      case 'here':
        this.show(tell.here);
        break;
      case 'access':
        this.answered();
        this.tell({ canWrite: tell.can_write });
        break;
      case 'trouble':
        this.tell({ trouble: tell.why });
        break;
      case 'closed':
        // The server is starting again, or it is really over.
        if (tell.why === 'stopped') return wire.close();
        this.now.how = 'over';
        wire.close();
        this.tell({ how: 'over', why: tell.why, others: [] });
        return;
    }
    this.changed();
  }

  /** Their places are in the text everybody has. Ours may be further on. */
  private show(here: readonly Guest[]): void {
    const { page, state } = this;
    if (!page || !state) return;
    const place = (at: number) => state.mine.reduce((now, { change }) => change.mapPos(Math.min(now, change.length)), at);
    const others = here.filter(({ client }) => client !== state.knownAs).map((guest) => ({ ...guest, ranges: guest.ranges.map(([from, to]): Place => [place(from), place(to)]) }));
    page.dispatch({ effects: setGuests.of(others) });
    this.tell({ others });
  }

  private changed(): void {
    const { state } = this;
    if (!state) return;
    const safe = state.mine.length === 0;
    this.tell({ safe, saved: safe && (state.version === 0 || this.savedTo >= state.version) });
    // A moment for the next letter, so that a word is one message.
    if (!safe) this.pushing ??= setTimeout(() => this.push(), 40);
    if (this.options.store) this.storing ??= setTimeout(this.storeNow, 400);
  }

  private push(): void {
    clearTimeout(this.pushing);
    this.pushing = undefined;
    const { page, state } = this;
    if (!page || !state || !this.ready || this.waiting || state.mine.length === 0 || !this.now.canWrite) return;
    const { changes, spec } = toSend(state);
    page.dispatch(spec);
    this.waiting = true;
    this.expect();
    this.say({ type: 'push', version: state.version, changes });
  }

  private moved(): void {
    this.moving ??= setTimeout(() => {
      this.moving = undefined;
      const { page, state } = this;
      if (!page || !state || !this.ready) return;
      // Places in the text everybody has. What is only here has no place there.
      const back = (at: number) => state.mine.reduceRight((now, { change }) => change.invertedDesc.mapPos(now), at);
      const ranges = page.state.selection.ranges.map(({ anchor, head }): Place => [back(anchor), back(head)]);
      this.say({ type: 'at', version: state.version, ranges });
    }, 80);
  }

  private say(ask: Ask): void {
    this.wire?.send(JSON.stringify(ask));
  }

  private readonly storeNow = () => {
    clearTimeout(this.storing);
    this.storing = undefined;
    const { state } = this;
    if (!state) return;
    this.options.store?.write(state.mine.length > 0 ? JSON.stringify(keep(state)) : null).then(() => (this.keeps = true), () => (this.keeps = false));
  };

  /** Closing the page would lose words that are nowhere else. The only time a
   * question is right, because nothing could bring them back. */
  private readonly leaving = (event: BeforeUnloadEvent) => {
    if (this.state && this.state.mine.length > 0 && !this.keeps) event.preventDefault();
  };

  private tell(news: Partial<LiveNow>): void {
    this.now = { ...this.now, ...news };
    const said = JSON.stringify(this.now);
    if (said === this.told) return;
    this.told = said;
    this.options.onNow?.(this.now);
  }
}
