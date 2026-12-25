// Where everybody else is in the text.

import { type ChangeDesc, type EditorState, type Extension, StateEffect, StateField } from '@codemirror/state';
import { Decoration, type DecorationSet, EditorView, WidgetType } from '@codemirror/view';
import type { Guest, Place } from './say.ts';
import { steps } from './text.ts';

export const setGuests = StateEffect.define<readonly Guest[]>();

/** Content may have a color of its own, and a name always stands beside it. */
const TINTS = ['someone', 'tint-purple', 'tint-orange', 'tint-blue', 'tint-pink', 'tint-green'];
const tintOf = (id: string) => TINTS[[...id].reduce((sum, char) => (sum * 31 + (char.codePointAt(0) ?? 0)) % 9973, 7) % TINTS.length] ?? 'someone';

class Caret extends WidgetType {
  readonly guest: Guest;
  readonly at: number;
  constructor(guest: Guest, at: number) {
    super();
    this.guest = guest;
    this.at = at;
  }
  override eq(other: Caret): boolean {
    return other.guest.client === this.guest.client && other.at === this.at;
  }
  override toDOM(): HTMLElement {
    const dom = document.createElement('span');
    dom.className = 'ed-guest';
    dom.style.setProperty('--who', `var(--${tintOf(this.guest.who.id)})`);
    const name = document.createElement('i');
    name.textContent = this.guest.who.name;
    dom.append(name);
    return dom;
  }
  override get estimatedHeight(): number {
    return -1;
  }
  override ignoreEvent(): boolean {
    return true;
  }
}

const draw = (guests: readonly Guest[], length: number): DecorationSet =>
  Decoration.set(guests.flatMap((guest) => guest.ranges.flatMap(([anchor, head]) => {
    const [a, b] = [Math.min(anchor, length), Math.min(head, length)];
    const caret = Decoration.widget({ widget: new Caret(guest, b), side: 1 }).range(b);
    if (a === b) return [caret];
    return [caret, Decoration.mark({ class: 'ed-guest-range', attributes: { style: `--who: var(--${tintOf(guest.who.id)})` } }).range(Math.min(a, b), Math.max(a, b))];
  })), true);

/** Moves everybody along with a change. Whoever made it goes on after it, and the
 * others stay in front, as in crates/nbk-live/src/room.rs. The server only says
 * where somebody is if that is somewhere else. */
const along = (guests: readonly Guest[], change: ChangeDesc, client?: string): Guest[] => guests.map((guest) => {
  const place = (at: number) => change.mapPos(Math.min(at, change.length), guest.client === client ? 1 : -1);
  return { ...guest, ranges: guest.ranges.map(([from, to]): Place => [place(from), place(to)]) };
});

const field = StateField.define<{ guests: readonly Guest[]; marks: DecorationSet }>({
  create: () => ({ guests: [], marks: Decoration.none }),
  update(value, tr) {
    let { guests } = value;
    const news = tr.effects.find((effect) => effect.is(setGuests));
    if (news) guests = news.value as readonly Guest[];
    else if (tr.docChanged) {
      const by = tr.annotation(steps) ?? [];
      guests = by.length > 0 ? by.reduce((all, { client, change }) => along(all, change, client), guests) : along(guests, tr.changes);
    }
    else return value;
    return { guests, marks: draw(guests, tr.newDoc.length) };
  },
  provide: (self) => EditorView.decorations.from(self, ({ marks }) => marks),
});

export const guests: Extension = field;
/** Where everybody else is. */
export const guestsIn = (state: EditorState): readonly Guest[] => state.field(field, false)?.guests ?? [];
