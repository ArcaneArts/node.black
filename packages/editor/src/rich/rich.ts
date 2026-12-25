// Rich text as somebody writes in it. The page holds what they see, and beside
// it the file. Every change to the page is made in the file as well, right where
// it belongs, and the page shows what the file says after that.

import { history, historyKeymap, invertedEffects, standardKeymap } from '@codemirror/commands';
import { EditorState, type Extension, Prec, StateEffect, StateField, Transaction, type TransactionSpec } from '@codemirror/state';
import { Decoration, type DecorationSet, drawSelection, dropCursor, EditorView, keymap, placeholder, WidgetType } from '@codemirror/view';
import { between } from '../between.ts';
import { finding } from '../code/find.ts';
import { align as aligned, apply, change, difference, dress, lineAt, type Put, typed, type Wanted } from './edit.ts';
import { type Align, type Line, type Look, type Rich, read, THING, type Thing } from './read.ts';

export interface RichOptions {
  hint?: string;
  covered?: { top?: number; bottom?: number };
  /** Somebody followed a link. */
  open?: (to: { address: string }) => void;
}

interface Held {
  rich: Rich;
  marks: DecorationSet;
  atoms: DecorationSet;
  /** Looks for whatever is typed next. */
  next: Wanted | null;
}

const setSource = StateEffect.define<Put>();
const setNext = StateEffect.define<Wanted | null>();

// Drawing.

/** 1440 of them are an inch, which is 96 pixels. */
const px = (twips: number) => `${Math.round(twips / 1.5) / 10}px`;

/** What black is on white. It takes the color of the page, so that it can be read
 * on a dark one too. */
function isInk(color: string): boolean {
  const part = (at: number) => Number.parseInt(color.slice(at, at + 2), 16);
  return Math.max(part(1), part(3), part(5)) < 48;
}

function fontOf(name: string): string {
  const plain = name.replace(/[^\p{L}\p{N} -]/gu, '');
  if (!plain) return '';
  const family = plain.replace(/PS(?:MT)?$|MT$/, '').replace(/-.*$/, '').replace(/(\p{Ll})(\p{Lu})/gu, '$1 $2');
  return `font-family:"${plain}","${family}",${/courier|mono|menlo|consol/i.test(plain) ? 'ui-monospace,monospace' : /times|roman|georgia|garamond|cambria|serif|book/i.test(plain) ? 'ui-serif,serif' : 'system-ui,sans-serif'}`;
}

function styleOf(look: Look): string {
  const lines = [look.under || look.link ? 'underline' : '', look.strike ? 'line-through' : ''].filter(Boolean).join(' ');
  return [
    fontOf(look.font),
    `font-size:${Math.round((look.size * 20) / 3) / 10}px`,
    look.bold ? 'font-weight:700' : '',
    look.italic ? 'font-style:italic' : '',
    lines && `text-decoration:${lines}`,
    look.color && !isInk(look.color) ? `color:${look.color}` : look.back ? 'color:#111' : '',
    look.back ? `background:${look.back}` : '',
    look.up ? `vertical-align:${look.up > 0 ? 'super' : 'sub'};line-height:0` : '',
  ].filter(Boolean).join(';');
}

function styleOfLine({ align, left, first, before, after }: Line): string {
  return [
    align === 'left' ? '' : `text-align:${align}`,
    left > 0 ? `padding-left:${px(Math.min(left, 7200))}` : '',
    first !== 0 ? `text-indent:${px(Math.max(-left, Math.min(first, 7200)))}` : '',
    before > 0 ? `padding-top:${px(Math.min(before, 1440))}` : '',
    after > 0 ? `padding-bottom:${px(Math.min(after, 1440))}` : '',
  ].filter(Boolean).join(';');
}

const pictures = new Map<string, string | null>();
/** A picture that is written in the file as numbers, as an address. */
function pictureOf(group: string): string | null {
  const key = `${group.length} ${group.slice(0, 200)} ${group.slice(-60)}`;
  const known = pictures.get(key);
  if (known !== undefined) return known;
  const kind = /\\(pngblip|jpegblip)/.exec(group)?.[1];
  let address: string | null = null;
  if (kind) {
    const inside = group.slice(1, -1).replace(/\{[^{}]*\}/g, '').replace(/\\[a-z]+-?\d* ?/gi, '').replace(/[^0-9a-f]/gi, '');
    let bytes = '';
    for (let at = 0; at + 1 < inside.length; at += 2) bytes += String.fromCharCode(Number.parseInt(inside.slice(at, at + 2), 16));
    address = `data:image/${kind === 'pngblip' ? 'png' : 'jpeg'};base64,${btoa(bytes)}`;
  }
  if (pictures.size > 60) pictures.clear();
  pictures.set(key, address);
  return address;
}

class Drawn extends WidgetType {
  readonly thing: Thing;
  readonly group: string;
  readonly style: string;
  /** The edge of the last cell in a row, which needs no line. */
  readonly last: boolean;
  constructor(thing: Thing, group: string, style: string, last: boolean) {
    super();
    this.last = last;
    this.thing = thing;
    this.group = group;
    this.style = style;
  }
  override eq(other: Drawn): boolean {
    return other.thing.is === this.thing.is && other.thing.shown === this.thing.shown && other.style === this.style && other.last === this.last && other.group === this.group;
  }
  override toDOM(): HTMLElement {
    const { is, shown } = this.thing;
    const dom = document.createElement('span');
    dom.className = `ed-rich-${is}${this.last ? ' ed-rich-end' : ''}`;
    if (is === 'dot') {
      dom.textContent = shown;
      dom.style.cssText = this.style;
    } else if (is === 'picture') {
      const address = pictureOf(this.group);
      const goal = Number(/\\picwgoal(\d+)/.exec(this.group.slice(0, 2000))?.[1] ?? 0);
      if (address) {
        const img = document.createElement('img');
        img.src = address;
        img.alt = 'Picture';
        if (goal > 0) img.style.width = px(goal);
        dom.append(img);
      } else dom.textContent = 'A picture that cannot be shown here';
    } else if (is === 'object') dom.textContent = 'Something from another program';
    return dom;
  }
  override ignoreEvent(): boolean {
    return false;
  }
}

function draw(rich: Rich): Pick<Held, 'marks' | 'atoms'> {
  const { text, look, looks, lines, things, source, from, to } = rich;
  const styles = looks.map((one) => Decoration.mark({ attributes: { style: styleOf(one), ...(one.link ? { 'data-link': one.link } : {}) }, class: one.link ? 'ed-rich-link' : '' }));
  const all = [];
  const atoms = [];
  let start = 0;
  for (const line of lines) {
    const next = text.indexOf('\n', start);
    const end = next < 0 ? text.length : next;
    const style = styleOfLine(line);
    if (style || line.cell) all.push(Decoration.line({ attributes: { style }, class: line.cell ? 'ed-rich-row' : '' }).range(start));
    for (let at = start; at < end;) {
      const thing = things.get(at);
      if (thing) {
        const one = Decoration.replace({ widget: new Drawn(thing, thing.is === 'picture' ? source.slice(from[at], to[at]) : '', thing.is === 'dot' && line.first < 0 ? `min-width:${px(-line.first)}` : '', thing.is === 'cell' && things.get(at + 1)?.is === 'row') }).range(at, at + 1);
        all.push(one);
        atoms.push(one);
        at += 1;
        continue;
      }
      const which = look[at];
      let stop = at + 1;
      while (stop < end && look[stop] === which && !things.has(stop)) stop += 1;
      const mark = styles[which ?? 0];
      if (mark) all.push(mark.range(at, stop));
      at = stop;
    }
    if (next < 0) break;
    start = next + 1;
  }
  return { marks: Decoration.set(all, true), atoms: Decoration.set(atoms) };
}

const hold = (rich: Rich, next: Wanted | null = null): Held => ({ rich, ...draw(rich), next });

// Changing.

const editsOf = (tr: Transaction) => {
  const edits: { from: number; to: number; insert: string }[] = [];
  tr.changes.iterChanges((from, to, _a, _b, insert) => edits.push({ from, to, insert: insert.toString() }));
  return edits;
};

/** The last answer. A change is looked at before it is let in, and again when it
 * is made. */
let last: { rich: Rich; next: Wanted | null; wanted: string; now: Rich } | null = null;

/** The file after a change to the page, if it then says what the page says. */
function follow(rich: Rich, tr: Transaction, next: Wanted | null): Rich | null {
  const wanted = tr.newDoc.toString();
  if (last && last.rich === rich && last.next === next && last.wanted === wanted) return last.now;
  const now = made(rich, tr, next, wanted);
  last = now && { rich, next, wanted, now };
  return now;
}

function made(rich: Rich, tr: Transaction, next: Wanted | null, wanted: string): Rich | null {
  const now = read(apply(rich.source, change(rich, editsOf(tr), next)));
  if (now.text === wanted) return now;
  // Several changes in one that the file cannot take one by one.
  const { from, to, insert } = difference(rich.text, wanted);
  const again = read(apply(rich.source, change(rich, [{ from, to, insert }], next)));
  return again.text === wanted ? again : null;
}

const held = StateField.define<Held>({
  create: () => hold(read('')),
  update(value, tr) {
    let next = value.next;
    let said = false;
    for (const effect of tr.effects) if (effect.is(setNext)) { next = effect.value; said = true; }
    const put = tr.effects.findLast((effect) => effect.is(setSource))?.value as Put | undefined;
    if (put) {
      const { source } = value.rich;
      const now = read(source.slice(0, put.from) + put.insert + source.slice(put.to));
      // Undoing something from before somebody else saved may not fit any more.
      if (now.text === tr.newDoc.toString()) return hold(now);
    }
    if (tr.docChanged) {
      const now = follow(value.rich, tr, tr.annotation(Transaction.remote) ? null : next);
      return now ? hold(now) : value;
    }
    if (said) return { ...value, next };
    return next && tr.selection ? { ...value, next: null } : value;
  },
  provide: (self) => [EditorView.decorations.from(self, ({ marks }) => marks), EditorView.atomicRanges.of((view) => view.state.field(self).atoms)],
});

/** What is typed takes the form that the file has for it, and a table keeps its
 * cells. */
const guard = (state: EditorState, tr: Transaction): TransactionSpec | readonly TransactionSpec[] | Transaction => {
  if (!tr.docChanged || tr.annotation(Transaction.remote) || tr.effects.some((effect) => effect.is(setSource))) return tr;
  const { rich, next } = state.field(held);
  let same = true;
  const edits = editsOf(tr).flatMap((edit) => {
    for (let at = edit.from; at < edit.to; at++) if (['cell', 'row'].includes(rich.things.get(at)?.is ?? '')) { same = false; return []; }
    const insert = typed(rich, edit.from, edit.insert.replace(/[\0-\x08\x0b-\x1f\x7f]/g, ''));
    same &&= insert === edit.insert;
    return [{ ...edit, insert }];
  });
  if (same) return follow(rich, tr, next) ? tr : [];
  if (edits.length === 0) return [];
  const last = edits.at(-1);
  const by = edits.slice(0, -1).reduce((sum, edit) => sum + edit.insert.length - (edit.to - edit.from), 0);
  return { changes: edits, selection: { anchor: (last?.from ?? 0) + by + (last?.insert.length ?? 0) }, effects: tr.effects, scrollIntoView: true, userEvent: tr.annotation(Transaction.userEvent) ?? 'input' };
};

/** The file as it is now. */
export const sourceOf = (state: EditorState): string => state.field(held).rich.source;

/** What a toolbar shows. */
export interface RichNow extends Pick<Look, 'bold' | 'italic' | 'under' | 'strike' | 'size' | 'color'> {
  align: Align;
}

export function richAt(state: EditorState): RichNow {
  const { rich, next } = state.field(held);
  const { from, to } = state.selection.main;
  const lookOf = (at: number) => rich.looks[rich.look[at] ?? 0];
  const isLetter = (at: number) => at >= 0 && at < rich.text.length && rich.text.charCodeAt(at) !== 10 && !rich.things.has(at);
  const align = rich.lines[lineAt(rich, from)]?.align ?? 'left';
  const first = from < to ? [...Array(Math.min(to - from, 5000)).keys()].map((at) => from + at).find(isLetter) : isLetter(from - 1) ? from - 1 : from;
  const look = lookOf(first ?? from) ?? { bold: false, italic: false, under: false, strike: false, size: 24, color: null };
  const { bold, italic, under, strike, size } = look;
  const color = look.color && isInk(look.color) ? null : look.color;
  const now = { bold, italic, under, strike, size, color, align };
  if (from === to) return { ...now, ...next };
  // On only if all of it is.
  for (let at = from; at < to; at++) {
    if (!isLetter(at)) continue;
    const one = lookOf(at);
    if (!one) continue;
    now.bold &&= one.bold;
    now.italic &&= one.italic;
    now.under &&= one.under;
    now.strike &&= one.strike;
  }
  return now;
}

const put = (view: EditorView, source: string): void => {
  const one = difference(sourceOf(view.state), source);
  if (one.from !== one.to || one.insert !== '') view.dispatch({ effects: setSource.of(one), userEvent: 'format' });
};

/** Changes how what is selected looks, or what is typed next. */
export function setLook(view: EditorView, wanted: Wanted): void {
  if (view.state.readOnly) return;
  const { rich, next } = view.state.field(held);
  const { from, to } = view.state.selection.main;
  if (from === to) return view.dispatch({ effects: setNext.of({ ...next, ...wanted }) });
  put(view, apply(rich.source, dress(rich, from, to, wanted)));
}

export function setAlign(view: EditorView, to: Align): void {
  if (view.state.readOnly) return;
  const { rich } = view.state.field(held);
  const { from, to: end } = view.state.selection.main;
  put(view, aligned(rich, lineAt(rich, from), lineAt(rich, end), to));
}

/** Another version of the file, from somebody else. Only what is different changes
 * here, and undo does not take their work back. */
export function replaceSource(view: EditorView, source: string): void {
  const old = view.state.field(held).rich;
  if (source === old.source) return;
  view.dispatch({
    changes: between(old.text, read(source).text),
    effects: setSource.of(difference(old.source, source)),
    annotations: [Transaction.remote.of(true), Transaction.addToHistory.of(false)],
  });
}

const toggle = (name: 'bold' | 'italic' | 'under' | 'strike') => (view: EditorView) => {
  setLook(view, { [name]: !richAt(view.state)[name] });
  return true;
};

export function rich(source: string, { hint, covered = {}, open }: RichOptions): { text: string; extension: Extension } {
  const first = read(source);
  const fine = typeof matchMedia === 'undefined' || matchMedia('(pointer: fine)').matches;
  const follow1 = (event: MouseEvent, view: EditorView): boolean => {
    const address = event.target instanceof HTMLElement ? event.target.closest<HTMLElement>('[data-link]')?.dataset.link : undefined;
    // In a page to write in, a plain press puts the cursor there.
    if (!address || !open || !(event.metaKey || event.ctrlKey || view.state.readOnly)) return false;
    open({ address });
    return true;
  };
  return {
    text: first.text,
    extension: [
      held.init(() => hold(first)),
      // Undo puts back the file as it was, and not only its words.
      invertedEffects.of((tr) => {
        const [before, after] = [tr.startState.field(held).rich.source, tr.state.field(held).rich.source];
        return before === after ? [] : [setSource.of(difference(after, before))];
      }),
      history(),
      EditorState.transactionFilter.of((tr) => guard(tr.startState, tr)),
      Prec.high(keymap.of([
        { key: 'Mod-b', run: toggle('bold') },
        { key: 'Mod-i', run: toggle('italic') },
        { key: 'Mod-u', run: toggle('under') },
        { key: 'Mod-Shift-x', run: toggle('strike') },
      ])),
      finding,
      keymap.of([...historyKeymap, ...standardKeymap]),
      fine ? drawSelection() : [],
      dropCursor(),
      hint ? placeholder(hint) : [],
      EditorView.lineWrapping,
      EditorView.clipboardOutputFilter.of((text) => text.replaceAll(THING, '')),
      EditorView.domEventHandlers({ mousedown: follow1 }),
      EditorView.scrollMargins.of(() => ({ top: (covered.top ?? 0) + 12, bottom: (covered.bottom ?? 0) + 24 })),
      EditorView.editorAttributes.of({ class: 'ed-page ed-rich' }),
      EditorView.contentAttributes.of({ spellcheck: 'true', autocorrect: 'on', autocapitalize: 'sentences' }),
    ],
  };
}
