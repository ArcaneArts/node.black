// Stands between an app and node.black. An app has no other way to anything.
//
// It hears messages from the locked frame and believes none of them. A request
// names a place by what the app calls it, and only places on the list lead
// anywhere. What is asked of the server is put together in `plan.ts`, and goes
// out as the person who has the app open, so it is never more than they have.

import type { Answer, Client, Input, Kind } from '@node-black/client';
import { addsLink, doIn, given, lookIn, No, NO_LINKS, type Place, replaced, type Request, tellsGuests } from '../kit/plan.ts';

export interface BrokerOptions {
  client: Client;
  /** What the person agreed to, by the names the app has for it. */
  places: ReadonlyMap<string, Place>;
  /** Whether the person has just pressed something, as far as the page can tell. That
   * can be something on the page itself. The frame says whether it was in there, and
   * both have to say yes: somebody may have taken over the frame. */
  pressed: () => boolean;
  tell: (id: number, answer: { ok?: unknown; error?: string }) => void;
  /** Something was changed. */
  onChanged?: (place: Place, undo: () => void) => void;
  now?: () => number;
}

/** Questions that are open at once. */
const MOST_OPEN = 40;
/** Questions in a minute, so that an app does not keep the server busy. */
const MOST_ASKED = 300;
/** How long one press counts, for an app that does one thing after another. */
const PRESS = 10_000;
/** Changes after one press. More at once are one request, such as `add_many`. */
const MOST_CHANGES = 20;

const isId = (id: unknown): id is number => typeof id === 'number' && Number.isSafeInteger(id);

export class Broker {
  readonly #it: BrokerOptions;
  readonly #open = new Map<number, () => void>();
  readonly #kinds = new Map<string, Promise<Kind>>();
  #asked: number[] = [];
  #pressedAt = -Infinity;
  #changes = 0;
  #closed = false;

  constructor(options: BrokerOptions) {
    this.#it = options;
  }

  /** One message from the frame. */
  hear(message: unknown): void {
    if (this.#closed || typeof message !== 'object' || message === null) return;
    // Only what JSON can say, before anybody looks at it. A message can carry things
    // that look like one thing here and are sent as another, such as a `String`.
    let it: Record<string, unknown>;
    try {
      it = JSON.parse(JSON.stringify(message)) as Record<string, unknown>;
    } catch {
      return;
    }
    if (!isId(it['id'])) return;
    const { id } = it;
    if (it['t'] === 'look') this.#guard(id, () => this.#look(id, it));
    else if (it['t'] === 'act') this.#guard(id, () => this.#act(id, it));
    else if (it['t'] === 'forget') this.#forget(id);
  }

  /** Ends everything. The app is closed, or is not allowed any more. */
  close(): void {
    this.#closed = true;
    for (const id of [...this.#open.keys()]) this.#forget(id);
  }

  #guard(id: number, does: () => Promise<void>): void {
    does().catch((e: unknown) => this.#tell(id, { error: e instanceof Error ? e.message : 'That did not work.' }));
  }
  #tell(id: number, answer: { ok?: unknown; error?: string }): void {
    if (!this.#closed) this.#it.tell(id, answer);
  }
  #forget(id: number): void {
    this.#open.get(id)?.();
    this.#open.delete(id);
  }

  #place(name: unknown): Place {
    const place = typeof name === 'string' ? this.#it.places.get(name) : undefined;
    if (!place) throw new No(`${typeof name === 'string' ? name : 'That'} is no place this app can use.`);
    return place;
  }

  /** What a place says of itself right now, with the columns of a table. */
  async #kind(place: Place): Promise<Kind> {
    const { kind } = await this.#it.client.ask('describe', { ref: place.ref });
    if (!kind) throw new No('Nothing is known about this place.');
    return kind;
  }

  async #look(id: number, { place: name, what, input }: Record<string, unknown>): Promise<void> {
    const place = this.#place(name);
    const now = (this.#it.now ?? Date.now)();
    this.#asked = this.#asked.filter((at) => now - at < 60_000);
    if (this.#open.has(id)) throw new No('This was asked already.');
    if (this.#open.size >= MOST_OPEN || this.#asked.length >= MOST_ASKED) throw new No('This app asks too much at once.');
    this.#asked.push(now);
    const request = lookIn(place, String(what), input);
    let stopped = false;
    this.#open.set(id, () => { stopped = true; });
    if (what === 'records') {
      // Drafts, votes and how far somebody has read are theirs alone.
      let kind = this.#kinds.get(place.ref);
      if (!kind) this.#kinds.set(place.ref, (kind = this.#kind(place)));
      const type = (request.input['query'] as { kind: string }).kind;
      const def = (await kind).records.find((one) => one.id === type);
      if (!def || def.personal) throw new No(`There is nothing called ${type} here. node_describe lists what there is.`);
    }
    if (stopped || this.#closed) return;
    const { client } = this.#it;
    // `lookIn` only makes these, each with the input that belongs to it.
    const { op, input: asks } = request as Request as { op: 'read'; input: Input<'read'> };
    let last: unknown;
    const look = () => {
      const { data, error, loading } = client.state(op, asks);
      if (loading || (data ?? error) === last) return;
      last = data ?? error;
      try {
        this.#tell(id, data === undefined ? { error: error?.message ?? 'That did not work.' } : { ok: given(String(what), data) });
      } catch (e) {
        this.#tell(id, { error: (e as Error).message });
      }
    };
    this.#open.set(id, client.subscribe(op, asks, look));
    look();
  }

  async #act(id: number, { place: name, action, input, on, pressed }: Record<string, unknown>): Promise<void> {
    const place = this.#place(name);
    const now = (this.#it.now ?? Date.now)();
    if (pressed === true && this.#it.pressed()) {
      // One press is one, however often it is looked at while it counts.
      if (now - this.#pressedAt > PRESS) this.#changes = 0;
      this.#pressedAt = now;
    }
    if (now - this.#pressedAt > PRESS) throw new No('An app can only change something right after somebody pressed something in it.');
    if ((this.#changes += 1) > MOST_CHANGES) throw new No('This is too much for one press. There is `add_many` for several rows.');
    const [kind, links] = await Promise.all([this.#kind(place), this.#links(place)]);
    const request = doIn(place, kind, action, input, on, links);
    if (tellsGuests(place, String(action))) await this.#noGuests(place, String(on));
    if (place.kind === 'note' && action === 'replace') await this.#sameLinks(place, request);
    if (this.#closed) return;
    const doing = this.#it.client.do('call', request.input as Input<'call'>, { quiet: true });
    const { reply } = (await doing.done) as Answer<'call'>;
    this.#it.onChanged?.(place, doing.undo);
    this.#tell(id, { ok: reply ?? null });
  }

  /** Words in a note can become a link with those around them. So it is about what the
   * note says then, and only if nobody changes it in between. */
  async #sameLinks(place: Place, request: Request): Promise<void> {
    const { text, rev } = await this.#it.client.ask('read', { ref: place.ref }) as { text: string | null; rev: number };
    if (typeof text !== 'string') throw new No('This note cannot be read as a text.');
    if (addsLink(text, replaced(text, request.input['input'] as Record<string, unknown>))) throw new No(NO_LINKS);
    request.input['base'] = rev;
  }

  /** The columns of a table whose values are links, by ID and by name. */
  async #links(place: Place): Promise<ReadonlySet<string>> {
    if (place.kind === 'calendar') return new Set(['url']);
    if (place.kind !== 'table') return new Set();
    const { items } = await this.#it.client.ask('query', { ref: place.ref, query: { kind: 'field', only: [{ field: 'type', is: 'one_of', value: ['web', 'email', 'phone'] }], sort: [], limit: 1000, after: null } } as unknown as Input<'query'>) as unknown as { items: { id: string; fields: { name?: unknown } }[] };
    return new Set(items.flatMap((one) => [one.id, String(one.fields.name ?? '')]).map((one) => one.trim().toLowerCase()));
  }

  /** Whoever is a guest of an event hears when it changes, also by mail. So a new
   * title would be a letter to anybody. */
  async #noGuests(place: Place, event: string): Promise<void> {
    const { items } = await this.#it.client.ask('query', { ref: place.ref, query: { kind: 'guest', only: [{ field: 'event', is: 'equal', value: event }], sort: [], limit: 1, after: null } } as unknown as Input<'query'>) as unknown as { items: unknown[] };
    if (items.length > 0) throw new No('This event has guests, and they would get a letter. Change it in the calendar.');
  }
}
