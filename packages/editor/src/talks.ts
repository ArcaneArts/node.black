// Comments on words: the words are marked, a face stands beside the paragraph,
// and both move along with the words. The server says where they are when a page
// opens. After that the editor knows better.

import { type EditorState, type Extension, Facet, type Range, StateEffect, StateField, type Text } from '@codemirror/state';
import { Decoration, type DecorationSet, EditorView, keymap, showTooltip, type Tooltip, ViewPlugin, type ViewUpdate, WidgetType } from '@codemirror/view';

export interface Talk {
  id: string;
  /** Who started it. */
  who: string;
  /** The words it is about, as the file says them. */
  quote: string;
  /** Where they are. Null when they are gone. */
  at: { from: number; to: number } | null;
}

/** What somebody wants to comment on. */
export interface Quote {
  /** As the file says it, with its marks. */
  quote: string;
  from: number;
  /** As somebody reads it. */
  words: string;
}

export interface Talking {
  /** Somebody pressed marked words or the face beside them. */
  onTalk?: ((id: string) => void) | undefined;
  /** Offers a comment on what is selected. */
  onQuote?: ((it: Quote) => void) | undefined;
}

export interface TalkingOptions {
  /** Asked for each time, so it is always the latest. */
  now: () => Talking;
  /** The words of a selection, without marks. */
  words: (state: EditorState) => string;
  /** Where a place in this text is in the file. A table cell is not at its start. */
  place?: (at: number) => number;
}

/** For the cells of a table, which have an editor of their own. */
export const talkingIn = Facet.define<TalkingOptions, TalkingOptions | null>({ combine: ([first]) => first ?? null });

const setTalks = StateEffect.define<{ talks: readonly Talk[]; chosen: string | null }>();
const offer = StateEffect.define<boolean>();

/** Where the words are. The place may be a little old, so they are looked for
 * around it. */
export function find(doc: Text, { quote, at }: Talk): { from: number; to: number } | null {
  if (!at) return null;
  const from = Math.min(at.from, doc.length);
  const to = Math.min(Math.max(at.to, from), doc.length);
  if (!quote || doc.sliceString(from, to) === quote) return from < to ? { from, to } : null;
  const near = 20_000;
  const start = Math.max(0, from - near);
  const text = doc.sliceString(start, Math.min(doc.length, from + near + quote.length));
  const after = text.indexOf(quote, from - start);
  const before = text.lastIndexOf(quote, from - start);
  const best = [after, before].filter((one) => one >= 0).sort((a, b) => Math.abs(a + start - from) - Math.abs(b + start - from))[0];
  // The words in it are others now, and that is the place all the same.
  if (best === undefined) return from < to ? { from, to } : null;
  return { from: start + best, to: start + best + quote.length };
}

class Face extends WidgetType {
  readonly talk: Talk;
  readonly on: boolean;
  /** How many others are on this line already. */
  readonly nth: number;
  constructor(talk: Talk, on: boolean, nth: number) {
    super();
    this.talk = talk;
    this.on = on;
    this.nth = nth;
  }
  override eq(other: Face): boolean {
    return other.talk.id === this.talk.id && other.talk.who === this.talk.who && other.on === this.on && other.nth === this.nth;
  }
  override toDOM(): HTMLElement {
    const dom = document.createElement('button');
    dom.type = 'button';
    dom.tabIndex = -1;
    dom.className = 'ed-talk-face';
    dom.dataset['talk'] = this.talk.id;
    if (this.on) dom.dataset['on'] = '';
    dom.style.setProperty('--nth', String(this.nth));
    dom.ariaLabel = `Comment by ${this.talk.who}`;
    dom.textContent = this.talk.who.slice(0, 1).toUpperCase();
    return dom;
  }
  override ignoreEvent(): boolean {
    return false;
  }
}

interface Placed {
  talks: readonly Talk[];
  chosen: string | null;
  marks: DecorationSet;
  faces: DecorationSet;
}

const mark = (id: string, on: boolean) => Decoration.mark({ class: 'ed-talk-words', attributes: { 'data-talk': id, ...(on ? { 'data-on': '' } : {}) }, talk: id });

function places(marks: DecorationSet): Map<string, { from: number; to: number }> {
  const out = new Map<string, { from: number; to: number }>();
  for (const at = marks.iter(); at.value; at.next()) out.set((at.value.spec as { talk: string }).talk, { from: at.from, to: at.to });
  return out;
}

function draw(state: EditorState, talks: readonly Talk[], chosen: string | null, known: ReadonlyMap<string, { from: number; to: number }>): Placed {
  const marks: Range<Decoration>[] = [];
  for (const talk of talks) {
    const at = known.get(talk.id) ?? find(state.doc, talk);
    if (at && at.from < at.to) marks.push(mark(talk.id, talk.id === chosen).range(at.from, at.to));
  }
  const set = Decoration.set(marks, true);
  return { talks, chosen, marks: set, faces: facesOf(state, talks, chosen, set) };
}

function facesOf(state: EditorState, talks: readonly Talk[], chosen: string | null, marks: DecorationSet): DecorationSet {
  const lines = new Map<number, number>();
  const faces: Range<Decoration>[] = [];
  const at = places(marks);
  for (const talk of talks) {
    const place = at.get(talk.id);
    // Words that nobody said something about, such as the ones a search found.
    if (!place || talk.who === '') continue;
    const line = state.doc.lineAt(place.from);
    const nth = lines.get(line.from) ?? 0;
    lines.set(line.from, nth + 1);
    faces.push(Decoration.widget({ widget: new Face(talk, talk.id === chosen, nth), side: 1 }).range(line.to));
  }
  return Decoration.set(faces, true);
}

const placed = StateField.define<Placed>({
  create: () => ({ talks: [], chosen: null, marks: Decoration.none, faces: Decoration.none }),
  update(old, tr) {
    const marks = tr.docChanged ? old.marks.map(tr.changes) : old.marks;
    for (const effect of tr.effects) if (effect.is(setTalks)) return draw(tr.state, effect.value.talks, effect.value.chosen, places(marks));
    if (!tr.docChanged) return old;
    return { ...old, marks, faces: old.talks.length > 0 ? facesOf(tr.state, old.talks, old.chosen, marks) : old.faces };
  },
  provide: (self) => [EditorView.decorations.from(self, ({ marks }) => marks), EditorView.decorations.from(self, ({ faces }) => faces)],
});

/** Shows these, and leaves the ones it knows where their words went. */
export function withTalks(view: EditorView, talks: readonly Talk[], chosen: string | null): void {
  const old = view.state.field(placed, false);
  if (!old) return;
  // It can be chosen before anybody knows where its words are, such as while the
  // text still loads. Then it comes into view once they are found.
  const was = chosen !== null && chosen === old.chosen && places(old.marks).has(chosen);
  view.dispatch({ effects: setTalks.of({ talks, chosen }) });
  const at = chosen !== null && !was ? places(view.state.field(placed).marks).get(chosen) : undefined;
  // Clear of what stands over the text at the bottom, which takes more of a phone.
  if (at) view.dispatch({ effects: EditorView.scrollIntoView(at.from, { y: 'nearest', yMargin: Math.min(180, innerHeight / 3.5) }) });
}

/** Where marked words are now, for tables, which draw their own cells. */
export function talksIn(state: EditorState, from: number, to: number): { id: string; from: number; to: number; on: boolean }[] {
  const value = state.field(placed, false);
  if (!value || value.talks.length === 0) return [];
  return [...places(value.marks)].filter(([, at]) => at.from < to && at.to > from).map(([id, at]) => ({ id, ...at, on: id === value.chosen }));
}
export const talksChanged = (update: ViewUpdate) => update.startState.field(placed, false) !== update.state.field(placed, false);

/** What is selected, without the spaces around it. */
function quoteOf(state: EditorState, { words, place = (at) => at }: TalkingOptions): Quote | null {
  const { from, to } = state.selection.main;
  const text = state.sliceDoc(from, to);
  const quote = text.trim();
  if (!quote) return null;
  return { quote, from: place(from + text.indexOf(quote)), words: words(state).trim() || quote };
}

function button(state: EditorState, options: TalkingOptions): Tooltip | null {
  if (state.selection.main.empty) return null;
  const coarse = typeof matchMedia !== 'undefined' && matchMedia('(pointer: coarse)').matches;
  return {
    pos: state.selection.main.to,
    above: false,
    create(view) {
      const dom = document.createElement('div');
      dom.className = 'ed-bubble ed-talk-offer';
      const press = document.createElement('button');
      press.type = 'button';
      press.textContent = 'Comment';
      press.addEventListener('mousedown', (event) => event.preventDefault());
      press.addEventListener('click', () => start(view, options));
      dom.append(press);
      // Under the handles of a phone's selection.
      return { dom, offset: { x: 0, y: coarse ? 30 : 6 } };
    },
  };
}

function start(view: EditorView, options: TalkingOptions): boolean {
  const { onQuote } = options.now();
  const it = onQuote ? quoteOf(view.state, options) : null;
  if (!onQuote || !it) return false;
  view.dispatch({ effects: offer.of(false) });
  onQuote(it);
  return true;
}

/** The button at a selection. It comes once somebody has finished selecting, and
 * goes with the next key. */
export function offerQuote(options: TalkingOptions): Extension {
  /** Once it was pressed, it stays away until something else is selected. */
  const shown = StateField.define<{ tip: Tooltip | null; done: boolean }>({
    create: () => ({ tip: null, done: false }),
    update(old, tr) {
      for (const effect of tr.effects) if (effect.is(offer)) return { tip: effect.value ? button(tr.state, options) : null, done: true };
      return tr.docChanged || tr.selection ? { tip: null, done: false } : old;
    },
    provide: (self) => showTooltip.from(self, ({ tip }) => tip),
  });
  const wait = ViewPlugin.fromClass(class {
    private readonly view: EditorView;
    private timer: ReturnType<typeof setTimeout> | undefined;
    private pressed = false;
    constructor(view: EditorView) {
      this.view = view;
      view.dom.addEventListener('pointerdown', this.press);
      for (const name of ['pointerup', 'pointercancel']) view.dom.ownerDocument.addEventListener(name, this.release);
    }
    private readonly press = () => (this.pressed = true);
    private readonly release = () => {
      if (!this.pressed) return;
      this.pressed = false;
      this.soon();
    };
    update(update: ViewUpdate) {
      if (update.selectionSet || update.docChanged) this.soon();
    }
    private soon() {
      clearTimeout(this.timer);
      this.timer = setTimeout(() => {
        const { state } = this.view;
        if (this.pressed || state.selection.main.empty || state.field(shown).done || !options.now().onQuote || !state.sliceDoc(state.selection.main.from, state.selection.main.to).trim()) return;
        this.view.dispatch({ effects: offer.of(true) });
      }, 180);
    }
    destroy() {
      clearTimeout(this.timer);
      this.view.dom.removeEventListener('pointerdown', this.press);
      for (const name of ['pointerup', 'pointercancel']) this.view.dom.ownerDocument.removeEventListener(name, this.release);
    }
  });
  /** Starts a comment on the selection, or opens the one the cursor is in. */
  const key = (view: EditorView) => {
    if (start(view, options)) return true;
    const at = (options.place ?? ((one) => one))(view.state.selection.main.head);
    const [first] = talksIn(view.state, at - 1, at + 1).sort((a, b) => a.to - a.from - (b.to - b.from));
    if (!first) return false;
    options.now().onTalk?.(first.id);
    return true;
  };
  return [shown, wait, keymap.of([{ key: 'Mod-Alt-m', run: key, preventDefault: true }])];
}

/** Whether there is room for faces beside a page. */
const room = ViewPlugin.fromClass(class {
  constructor(view: EditorView) {
    this.look(view);
  }
  update(update: ViewUpdate) {
    if (update.geometryChanged) this.look(update.view);
  }
  private look(view: EditorView) {
    view.requestMeasure({
      key: this,
      read: () => (view.dom.parentElement?.clientWidth ?? 0) >= 720,
      write: (wide) => void view.dom.toggleAttribute('data-room', wide),
    });
  }
});

export function talking(options: TalkingOptions): Extension {
  return [
    placed,
    room,
    talkingIn.of(options),
    offerQuote(options),
    EditorView.domEventHandlers({
      click(event, view) {
        const { onTalk } = options.now();
        if (!onTalk || !(event.target instanceof Element) || !view.state.selection.main.empty) return false;
        // The shortest one, where several are on the same words.
        const all: HTMLElement[] = [];
        for (let dom = event.target.closest<HTMLElement>('[data-talk]'); dom; dom = dom.parentElement?.closest<HTMLElement>('[data-talk]') ?? null) all.push(dom);
        const known = places(view.state.field(placed).marks);
        const length = (dom: HTMLElement) => {
          const at = known.get(dom.dataset['talk'] ?? '');
          return at ? at.to - at.from : Number.POSITIVE_INFINITY;
        };
        const [first] = all.sort((a, b) => length(a) - length(b));
        const id = first?.dataset['talk'];
        if (!id) return false;
        onTalk(id);
        return false;
      },
    }),
  ];
}
