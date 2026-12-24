// Draws the part of the page that is on the screen. Marks are hidden, and what
// they mean is shown. It reads paragraphs the same way editing does, so the two
// cannot disagree about what a star is.

import { syntaxTree } from '@codemirror/language';
import { type EditorState, type Extension, type Range, RangeSet } from '@codemirror/state';
import { Decoration, type DecorationSet, EditorView, ViewPlugin, type ViewUpdate } from '@codemirror/view';
import type { SyntaxNode, Tree } from '@lezer/common';
import type { Atom, Format, Wrap } from './inline.ts';
import { describe, type Flat, flatAt, frontOpen, isEmptyParagraph, isOpenBreak, type LineInfo, rawLine, toFile } from './lines.ts';
import { atomsOf } from './reading.ts';
import { FrontTop } from './front.ts';
import { Box, CodeTop, Letter, Named, Note, Picture, Point, Quiet, Rule } from './widgets.ts';

const hide = Decoration.replace({});
export const LOOKS: Record<Format, string> = { strong: 'nb-strong', em: 'nb-em', strike: 'nb-strike', code: 'nb-inline-code', link: 'nb-link', html: 'nb-html' };

class Drawing {
  readonly marks: Range<Decoration>[] = [];
  readonly hidden: Range<Decoration>[] = [];
  private readonly state: EditorState;
  private readonly tree: Tree;
  private readonly drawn = new Set<number>();
  private readonly counts = new Map<number, Map<number, string>>();

  constructor(state: EditorState) {
    this.state = state;
    this.tree = syntaxTree(state);
  }

  /** Everything from one place to another. */
  range(from: number, to: number) {
    const { doc } = this.state;
    let line = doc.lineAt(from);
    for (;;) {
      this.line(describe(this.state, line, this.tree));
      if (line.to >= to || line.number === doc.lines) return;
      line = doc.line(line.number + 1);
    }
  }

  private hide(from: number, to: number) {
    if (from < to) this.hidden.push(hide.range(from, to));
  }

  private put(from: number, to: number, widget: Decoration) {
    this.hidden.push(widget.range(from, to));
  }

  private line(info: LineInfo) {
    const { line, kind } = info;
    if (this.drawn.has(line.from) || kind === 'table' || (kind === 'front' && !this.state.field(frontOpen, false))) return;
    this.drawn.add(line.from);
    const raw = this.state.field(rawLine, false) === line.from;
    const classes = ['nb-line'];
    const inside = info.items.length;
    if (kind === 'blank') classes.push(isEmptyParagraph(this.state, info) ? 'nb-words' : 'nb-gap');
    else if (kind === 'heading') classes.push('nb-heading', `nb-h${info.level}`);
    else if (kind === 'code' || kind === 'fence') classes.push('nb-code', ...this.edges(info, raw));
    else if (kind === 'under' || (kind === 'rule' && !raw)) classes.push(kind === 'under' ? 'nb-under' : 'nb-rule-line');
    else if (kind === 'raw' || kind === 'front') classes.push('nb-raw', ...(kind === 'front' ? ['nb-front-open'] : []));
    else classes.push('nb-words');
    if (info.items.some((item) => item.starts)) classes.push('nb-item');
    if (info.footnote) classes.push('nb-footnote');
    if (info.task?.done) classes.push('nb-done');
    const style = `--in:${inside + (info.footnote ? 1 : 0)};--quotes:${info.quotes}`;
    this.marks.push(Decoration.line({ class: classes.join(' '), attributes: inside > 0 || info.quotes > 0 || info.footnote ? { style } : {} }).range(line.from));

    if (raw && kind !== 'words') return;
    if (kind === 'under') return this.hide(line.from, line.to);
    if (kind === 'rule') return this.put(line.from, line.to, Decoration.replace({ widget: new Rule() }));
    if (kind === 'fence') {
      if (!info.first) return this.hide(line.from, line.to);
      const language = /^(?:`+|~+)\s*(\S*)/.exec(line.text.slice(info.start - line.from))?.[1] ?? '';
      this.prefix(info, line.from);
      return this.put(info.start, line.to, Decoration.replace({ widget: new CodeTop(language, this.state.readOnly) }));
    }
    if (kind === 'blank') return this.hide(line.from, info.quotes > 0 ? line.to : line.from);
    this.prefix(info, line.from);
    if (kind === 'front' && /^(?:---|\.\.\.)\s*$/.test(line.text)) return info.first ? this.put(line.from, line.to, Decoration.replace({ widget: new FrontTop() })) : this.hide(line.from, line.to);
    if (kind === 'code' || kind === 'raw' || kind === 'front') return;
    // A paragraph on several lines is drawn at its first one.
    const flat = flatAt(this.state, info);
    if (!flat) return;
    const start = flat.parts[0]?.from ?? line.from;
    if (this.drawn.has(-start - 1)) return;
    this.drawn.add(-start - 1);
    this.words(flat, info);
  }

  /** What a line starts with: bullets, numbers, boxes, and what is not shown. */
  private prefix(info: LineInfo, from: number) {
    let at = from;
    const own = info.items.filter((item) => item.starts);
    for (const item of own) {
      this.hide(at, item.mark.from);
      const last = item === own.at(-1);
      if (last && info.task) {
        this.hide(item.mark.from, info.task.from);
        this.put(info.task.from, info.task.to, Decoration.replace({ widget: new Box(info.task.done) }));
        at = info.task.to;
        continue;
      }
      this.put(item.mark.from, item.mark.to, Decoration.replace({ widget: new Point(item.ordered ? this.number(item.node) : null) }));
      at = item.mark.to;
    }
    if (info.footnote) {
      this.hide(at, info.footnote.from);
      const label = this.state.sliceDoc(info.footnote.from + 2, info.footnote.to - 2);
      this.put(info.footnote.from, info.footnote.to, Decoration.replace({ widget: new Point(label) }));
      at = info.footnote.to;
    }
    this.hide(at, info.start);
  }

  /** The number an item has on the page, whatever the file says. */
  private number(item: SyntaxNode): string {
    const list = item.parent;
    if (!list) return '';
    let all = this.counts.get(list.from);
    if (!all) {
      all = new Map();
      this.counts.set(list.from, all);
      let next: number | null = null;
      for (const one of list.getChildren('ListItem')) {
        const mark = one.getChild('ListMark');
        if (!mark) continue;
        next ??= Number.parseInt(this.state.sliceDoc(mark.from, mark.to), 10);
        all.set(one.from, `${next++}${this.state.sliceDoc(mark.to - 1, mark.to)}`);
      }
    }
    return all.get(item.from) ?? '';
  }

  private words(flat: Flat, info: LineInfo) {
    const { parts } = flat;
    const atoms = atomsOf(this.state, flat);
    const end = parts.at(-1)?.to ?? 0;
    const at = (place: number) => toFile(flat, place);
    // The closing "##" of a heading, or a backslash that waits for a word.
    if (info.kind === 'heading' && info.leaf && end < info.leaf.to && info.leaf.name.startsWith('ATX')) this.hide(end, info.leaf.to);
    const next = end < this.state.doc.length ? this.state.doc.line(Math.min(this.state.doc.lines, this.state.doc.lineAt(end).number + 1)) : null;
    if (next && isOpenBreak(this.state, next)) this.hide(end, next.from - 1);

    let place = 0;
    const open = new Map<Wrap, number>();
    const close = (wrap: Wrap, to: number) => {
      const from = open.get(wrap);
      open.delete(wrap);
      if (from !== undefined && from < to) this.marks.push(this.look(wrap, flat).range(from, to));
    };
    const alone = atoms.length === 1 && atoms[0]?.kind === 'object';
    for (const atom of atoms) {
      const from = at(atom.at);
      if (atom.at > place) this.covered(flat, place, atom.at);
      const to = atom.kind === 'soft' ? from : this.upTo(flat, atom);
      for (const wrap of [...open.keys()]) if (!atom.wraps.includes(wrap)) close(wrap, at(wrap.to));
      for (const wrap of atom.wraps) if (!open.has(wrap)) open.set(wrap, from);
      this.atom(atom, from, to, alone);
      place = atom.at + atom.src.length;
    }
    for (const wrap of [...open.keys()]) close(wrap, at(wrap.to));
    if (place < flat.text.length) this.covered(flat, place, flat.text.length);
  }

  /** Hides part of a paragraph, line by line. */
  private covered(flat: Flat, from: number, to: number) {
    for (const part of flat.parts) {
      const a = Math.max(from, part.at);
      const b = Math.min(to, part.at + part.to - part.from);
      if (a < b) this.hide(part.from + a - part.at, part.from + b - part.at);
    }
  }

  private upTo(flat: Flat, atom: Atom): number {
    const part = flat.parts.findLast((one) => one.at <= atom.at);
    return part ? Math.min(part.to, part.from + atom.at + atom.src.length - part.at) : 0;
  }

  private look(wrap: Wrap, flat: Flat): Decoration {
    const name = LOOKS[wrap.format];
    if (wrap.format === 'link') {
      const inside = /^\]\(\s*(?:<([^>]*)>|(\S*?))(?:\s[^]*)?\)$/.exec(wrap.close);
      const address = inside ? (inside[1] ?? inside[2] ?? '') : wrap.open === '<' || wrap.open === '' ? flat.text.slice(wrap.from, wrap.to) : '';
      return Decoration.mark({ class: name, attributes: { 'data-address': address, 'data-label': wrap.close.startsWith('][') ? wrap.close.slice(2, -1) : '' }, inclusive: false });
    }
    const tag = wrap.format === 'html' ? /^<(\w+)/.exec(wrap.open)?.[1]?.toLowerCase() : undefined;
    return Decoration.mark({ class: name, ...(tag ? { tagName: tag } : {}), inclusive: true });
  }

  private atom(atom: Atom, from: number, to: number, alone: boolean) {
    const { kind, src, show } = atom;
    if (kind === 'soft') return;
    if (kind === 'hard') {
      if (src.startsWith('<')) this.put(from, to, Decoration.replace({ widget: new Letter('\n') }));
      else this.hide(from, to);
      return;
    }
    if (kind === 'char') {
      if (src === show) return;
      if (src.startsWith('\\')) this.hide(from, from + 1);
      else this.put(from, to, Decoration.replace({ widget: new Letter(show) }));
      return;
    }
    if (src.startsWith('![')) {
      const { address, words } = pictureOf(this.state, src);
      this.put(from, to, Decoration.replace({ widget: new Picture(address, words, alone) }));
    } else if (src.startsWith('[^')) this.put(from, to, Decoration.replace({ widget: new Note(src.slice(2, -1)) }));
    else if (src.startsWith('[[')) this.put(from, to, Decoration.replace({ widget: new Named(src) }));
    else this.put(from, to, Decoration.replace({ widget: new Quiet(src) }));
  }

  private edges(info: LineInfo, raw: boolean): string[] {
    const { leaf, line, kind } = info;
    if (!leaf) return [];
    const last = this.state.doc.lineAt(leaf.to).number === line.number;
    if (kind === 'fence') return raw ? ['nb-code-raw', 'nb-first'] : info.first ? ['nb-fence', 'nb-first'] : ['nb-fence-end', 'nb-last'];
    return [...(info.first ? ['nb-first'] : []), ...(last ? ['nb-last'] : [])];
  }
}

/** Where a picture is, and the words for people who cannot see it. */
export function pictureOf(state: EditorState, src: string): { address: string; words: string } {
  const found = /^!\[([^]*?)\](?:\(\s*(?:<([^>]*)>|([^\s)]*))[^]*\)|\[([^\]]*)\])?$/.exec(src);
  const words = (found?.[1] ?? '').replace(/[*_`]/g, '');
  const address = found?.[2] ?? found?.[3];
  if (address !== undefined) return { address, words };
  const name = (found?.[4] || found?.[1] || '').trim().toLowerCase();
  for (const iter = state.doc.iterLines(); !iter.next().done;) {
    const line = iter.value.includes(']:') ? /^\s*\[([^\]]+)\]:\s*<?([^\s>]+)/.exec(iter.value) : null;
    if (line?.[1]?.trim().toLowerCase() === name) return { address: line[2] ?? '', words };
  }
  return { address: '', words };
}

export interface Drawn {
  marks: DecorationSet;
  hidden: DecorationSet;
}

export function draw(state: EditorState, ranges: readonly { from: number; to: number }[]): Drawn {
  const drawing = new Drawing(state);
  for (const { from, to } of ranges) drawing.range(from, to);
  return { marks: RangeSet.of(drawing.marks, true), hidden: RangeSet.of(drawing.hidden, true) };
}

const plugin = ViewPlugin.fromClass(
  class {
    drawn: Drawn;
    private tree: Tree;
    constructor(view: EditorView) {
      this.drawn = draw(view.state, view.visibleRanges);
      this.tree = syntaxTree(view.state);
    }
    update(update: ViewUpdate) {
      const tree = syntaxTree(update.state);
      const typing = update.state.field(rawLine, false) !== update.startState.field(rawLine, false);
      const front = update.state.field(frontOpen, false) !== update.startState.field(frontOpen, false);
      if (!update.docChanged && !update.viewportChanged && !typing && !front && tree === this.tree) return;
      this.tree = tree;
      this.drawn = draw(update.state, update.view.visibleRanges);
    }
  },
  {
    provide: (self) => [
      EditorView.decorations.of((view) => view.plugin(self)?.drawn.marks ?? Decoration.none),
      EditorView.decorations.of((view) => view.plugin(self)?.drawn.hidden ?? Decoration.none),
      EditorView.atomicRanges.of((view) => view.plugin(self)?.drawn.hidden ?? Decoration.none),
    ],
  },
);

export const marks: Extension = plugin;
