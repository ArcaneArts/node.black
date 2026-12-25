// The part of the text that everybody has, and what was typed here since. The
// server puts all changes in one order. What was typed here moves over the
// changes that came first, with the same steps as in crates/nbk-live/src/room.rs.

import { Annotation, ChangeSet, EditorState, type Extension, StateField, Text, Transaction, type TransactionSpec } from '@codemirror/state';
import { between } from '../between.ts';
import type { ChangeJson, Update } from './say.ts';

/** A change made here that the server has not confirmed yet. */
interface Mine {
  change: ChangeSet;
  /** On its way. It may have arrived without the answer coming back. */
  sent: boolean;
}

export interface Shared {
  client: string;
  /** What the server calls this editor. Others hear `client` too, so the server
   * adds the account to it. */
  knownAs: string;
  /** This time of working on the text, once the server said so. */
  session: string | null;
  version: number;
  /** The text at that version. */
  known: Text;
  mine: readonly Mine[];
  /** How many changes from here were confirmed, ever. */
  confirmed: number;
}

const settled = Annotation.define<Shared>();

export const shared = StateField.define<Shared | null>({
  create: () => null,
  update(value, tr) {
    const next = tr.annotation(settled);
    if (next) return next;
    if (!value || !tr.docChanged) return value;
    const last = value.mine.at(-1);
    // What has not been sent yet is one change, however long it takes.
    const mine = last && !last.sent ? [...value.mine.slice(0, -1), { change: last.change.compose(tr.changes), sent: false }] : [...value.mine, { change: tr.changes, sent: false }];
    return { ...value, mine };
  },
});

const HALF = /\p{Surrogate}/u;
/** Half of an emoji cannot be sent to anybody, so it never gets into the text. */
const whole = EditorState.transactionFilter.of((tr) => {
  if (!tr.docChanged || tr.annotation(settled)) return tr;
  let broken = false;
  tr.changes.iterChanges((_a, _b, _c, _d, text) => {
    broken ||= HALF.test(text.toString());
  });
  if (!broken) return tr;
  const changes: { from: number; to: number; insert: string }[] = [];
  tr.changes.iterChanges((from, to, _c, _d, text) => changes.push({ from, to, insert: text.toString().replace(new RegExp(HALF, 'gu'), '\uFFFD') }));
  return [{ changes, selection: tr.selection, effects: tr.effects, scrollIntoView: tr.scrollIntoView }];
});

export const sharing = (start: Shared): Extension => [shared.init(() => start), whole];

const applied = (change: ChangeSet, text: Text) => change.apply(text);

/** Moves what was typed here over a change that came first. Returns that change
 * as it is for the text on the screen. */
function over(mine: readonly Mine[], theirs: ChangeSet): { mine: Mine[]; theirs: ChangeSet } {
  let other = theirs;
  const moved = mine.map(({ change, sent }) => {
    const next = change.map(other);
    other = other.map(change, true);
    return { change: next, sent };
  });
  return { mine: moved, theirs: other };
}

/** What others did, one after the other, as it is for the text on the screen. */
export const steps = Annotation.define<readonly { client: string; change: ChangeSet }[]>();

/** What the page has to do for a new state. It is nobody's to undo. */
const step = (next: Shared, changes: ChangeSet | null, by: readonly { client: string; change: ChangeSet }[] = []): TransactionSpec => ({
  ...(changes && !changes.empty ? { changes } : {}),
  annotations: [settled.of(next), steps.of(by), Transaction.addToHistory.of(false), Transaction.remote.of(true)],
  filter: false,
});

/** Takes in what the server confirmed, from here or from others. */
export function take(state: Shared, updates: readonly Update[]): TransactionSpec {
  let { known, version, confirmed } = state;
  let mine: readonly Mine[] = state.mine;
  let seen: ChangeSet | null = null;
  const by: { client: string; change: ChangeSet }[] = [];
  for (const { client, change: json } of updates) {
    const change = ChangeSet.fromJSON(json);
    known = applied(change, known);
    version += 1;
    if (client === state.knownAs && mine.length > 0) {
      mine = mine.slice(1);
      confirmed += 1;
      continue;
    }
    const moved = over(mine, change);
    mine = moved.mine;
    by.push({ client, change: moved.theirs });
    seen = seen ? seen.compose(moved.theirs) : moved.theirs;
  }
  return step({ ...state, known, version, confirmed, mine }, seen, by);
}

/** Starts from the whole text again, after being away for longer. What was typed
 * here meanwhile stays. */
export function restart(state: Shared, { session, version, text, accepted }: { session: string; version: number; text: string; accepted: number }): TransactionSpec {
  let { known, confirmed } = state;
  let mine: readonly Mine[] = state.mine;
  // These arrived, though their answer did not. They are in the text already.
  while (confirmed < accepted && mine[0]) {
    known = applied(mine[0].change, known);
    mine = mine.slice(1);
    confirmed += 1;
  }
  const now = Text.of(text.split('\n'));
  const moved = over(mine, between(known.toString(), text));
  // One change is enough for all of it. The server refuses more work than any
  // person makes, and what it refused must not come again as it was.
  const all = moved.mine.reduce<ChangeSet | null>((sum, { change }) => (sum ? sum.compose(change) : change), null);
  const next: Shared = { ...state, session, version, known: now, confirmed: Math.max(confirmed, accepted), mine: all ? [{ change: all, sent: false }] : [] };
  return step(next, moved.theirs);
}

/** Marks everything typed so far as sent, and returns it. */
export function toSend(state: Shared): { changes: ChangeJson[]; spec: TransactionSpec } {
  const mine = state.mine.map(({ change }) => ({ change, sent: true }));
  return { changes: mine.map(({ change }) => change.toJSON() as ChangeJson), spec: step({ ...state, mine }, null) };
}

/** What survives closing the page, or losing the connection for a week. */
export interface Kept {
  client: string;
  knownAs: string;
  session: string | null;
  version: number;
  known: string;
  mine: { change: ChangeJson; sent: boolean }[];
  confirmed: number;
}

export const keep = ({ known, mine, ...rest }: Shared): Kept => ({ ...rest, known: known.toString(), mine: mine.map(({ change, sent }) => ({ change: change.toJSON() as ChangeJson, sent })) });

export function unkeep({ known, mine, ...rest }: Kept): { state: Shared; text: string } {
  const all = mine.map(({ change, sent }) => ({ change: ChangeSet.fromJSON(change), sent }));
  const start = Text.of(known.split('\n'));
  return { state: { ...rest, known: start, mine: all }, text: all.reduce((text, { change }) => applied(change, text), start).toString() };
}

/** For a text nobody has been in yet. The server compares it with its own. */
export const fresh = (text: string): Shared => ({ client: name(), knownAs: '', session: null, version: 0, known: Text.of(text.split('\n')), mine: [], confirmed: 0 });

/** `randomUUID` is missing on plain HTTP, which is how a server at home is often
 * reached. */
const name = () => [...crypto.getRandomValues(new Uint8Array(16))].map((byte) => byte.toString(16).padStart(2, '0')).join('');
