// What is shown beside the lines: which ones changed, which have comments, and
// where something is wrong.

import { Chunk } from '@codemirror/merge';
import { type EditorState, type Extension, RangeSet, RangeSetBuilder, StateEffect, StateField, Text } from '@codemirror/state';
import { Decoration, type DecorationSet, EditorView, gutter, GutterMarker, hoverTooltip, ViewPlugin } from '@codemirror/view';

export interface Comment {
  id: string;
  /** Counted from 1. */
  line: number;
  /** Who started it, shown as a letter. */
  who: string;
}

export interface Problem {
  /** Counted from 1, as compilers do. */
  line: number;
  column?: number;
  /** How many letters it is about. Without it, the rest of the line. */
  length?: number;
  text: string;
  /** Something that will not work, or something to look at. */
  how: 'wrong' | 'maybe';
}

export interface BesideOptions {
  onComment?: (id: string) => void;
  /** Offers a comment on every line. */
  onNewComment?: (line: number) => void;
}

const setWas = StateEffect.define<Text | null>();
const setComments = StateEffect.define<readonly Comment[]>();
const setProblems = StateEffect.define<readonly Problem[]>();

/** The lines to compare with, such as the last commit. */
export const compareWith = (text: string | null) => setWas.of(text === null ? null : Text.of(text.split('\n')));
export const withComments = (all: readonly Comment[]) => setComments.of(all);
export const withProblems = (all: readonly Problem[]) => setProblems.of(all);

const QUICK = { scanLimit: 200, timeout: 100 };

interface Changed {
  was: Text | null;
  chunks: readonly Chunk[];
}

const changed = StateField.define<Changed>({
  create: () => ({ was: null, chunks: [] }),
  update(value, tr) {
    let { was, chunks } = value;
    for (const effect of tr.effects) if (effect.is(setWas)) return { was: effect.value, chunks: effect.value ? Chunk.build(effect.value, tr.newDoc, QUICK) : [] };
    if (was && tr.docChanged) chunks = Chunk.updateB(chunks, was, tr.newDoc, tr.changes, QUICK);
    return chunks === value.chunks ? value : { was, chunks };
  },
});

class Bar extends GutterMarker {
  readonly how: 'added' | 'changed' | 'removed';
  constructor(how: 'added' | 'changed' | 'removed') {
    super();
    this.how = how;
  }
  override eq(other: Bar): boolean {
    return other.how === this.how;
  }
  override toDOM(): Node {
    const dom = document.createElement('i');
    dom.className = `ed-bar-${this.how}`;
    dom.title = { added: 'New', changed: 'Changed', removed: 'Something was removed here' }[this.how];
    return dom;
  }
}

const added = new Bar('added');
const altered = new Bar('changed');
const removed = new Bar('removed');

const bars = StateField.define<RangeSet<GutterMarker>>({
  create: () => RangeSet.empty,
  update(old, tr) {
    const { chunks } = tr.state.field(changed);
    if (chunks === tr.startState.field(changed).chunks) return old;
    const out = new RangeSetBuilder<GutterMarker>();
    const { doc } = tr.state;
    for (const chunk of chunks) {
      if (chunk.fromB === chunk.toB) {
        out.add(doc.lineAt(Math.min(doc.length, chunk.fromB)).from, doc.lineAt(Math.min(doc.length, chunk.fromB)).from, removed);
        continue;
      }
      for (let line = doc.lineAt(chunk.fromB); line.from < chunk.toB; line = doc.line(line.number + 1)) {
        out.add(line.from, line.from, chunk.fromA === chunk.toA ? added : altered);
        if (line.number === doc.lines) break;
      }
    }
    return out.finish();
  },
});

class Face extends GutterMarker {
  readonly id: string;
  readonly who: string;
  constructor(id: string, who: string) {
    super();
    this.id = id;
    this.who = who;
  }
  override eq(other: Face): boolean {
    return other.id === this.id && other.who === this.who;
  }
  override toDOM(): Node {
    const dom = document.createElement('button');
    dom.type = 'button';
    dom.className = 'ed-face';
    dom.textContent = this.who.slice(0, 1).toUpperCase();
    dom.ariaLabel = `Read the comment by ${this.who}`;
    return dom;
  }
}

const place = (state: EditorState, line: number) => state.doc.line(Math.max(1, Math.min(state.doc.lines, line)));

const faces = StateField.define<RangeSet<GutterMarker>>({
  create: () => RangeSet.empty,
  update(old, tr) {
    let next = old.map(tr.changes);
    for (const effect of tr.effects) {
      if (effect.is(setComments)) next = RangeSet.of(effect.value.map(({ id, line, who }) => new Face(id, who).range(place(tr.state, line).from)), true);
    }
    return next;
  },
});

interface Trouble {
  marks: DecorationSet;
  dots: RangeSet<GutterMarker>;
}

class Dot extends GutterMarker {
  readonly how: Problem['how'];
  readonly text: string;
  constructor(how: Problem['how'], text: string) {
    super();
    this.how = how;
    this.text = text;
  }
  override eq(other: Dot): boolean {
    return other.how === this.how && other.text === this.text;
  }
  override toDOM(): Node {
    const dom = document.createElement('i');
    dom.className = `ed-dot ed-${this.how}`;
    dom.title = this.text;
    return dom;
  }
}

const troubles = StateField.define<Trouble>({
  create: () => ({ marks: Decoration.none, dots: RangeSet.empty }),
  update(old, tr) {
    for (const effect of tr.effects) {
      if (!effect.is(setProblems)) continue;
      const { state } = tr;
      const spans = effect.value.map((problem) => {
        const line = place(state, problem.line);
        const from = Math.min(line.to, line.from + Math.max(0, (problem.column ?? 1) - 1));
        const to = Math.min(line.to, problem.length === undefined ? line.to : from + problem.length);
        return { problem, line, from: from === to ? Math.max(line.from, from - 1) : from, to };
      });
      return {
        marks: Decoration.set(spans.filter(({ from, to }) => from < to).map(({ problem, from, to }) => Decoration.mark({ class: `ed-trouble ed-${problem.how}`, problem }).range(from, to)), true),
        dots: RangeSet.of(spans.map(({ problem, line }) => new Dot(problem.how, problem.text).range(line.from)), true),
      };
    }
    return tr.docChanged ? { marks: old.marks.map(tr.changes), dots: old.dots.map(tr.changes) } : old;
  },
  provide: (field) => EditorView.decorations.from(field, (value) => value.marks),
});

const about = hoverTooltip((view, pos) => {
  const said: { from: number; to: number; text: string }[] = [];
  view.state.field(troubles).marks.between(pos, pos, (from, to, mark) => {
    const { problem } = mark.spec as { problem?: Problem };
    if (problem) said.push({ from, to, text: problem.text });
  });
  const [first] = said;
  if (!first) return null;
  return {
    pos: first.from,
    end: first.to,
    create() {
      const dom = document.createElement('div');
      dom.className = 'ed-about';
      dom.append(...said.map(({ text }) => Object.assign(document.createElement('p'), { textContent: text })));
      return { dom };
    },
  };
}, { hoverTime: 250 });

class Offer extends GutterMarker {
  override toDOM(): Node {
    const dom = document.createElement('button');
    dom.type = 'button';
    dom.className = 'ed-face ed-offer';
    dom.textContent = '+';
    dom.ariaLabel = 'Comment on this line';
    dom.tabIndex = -1;
    return dom;
  }
}
const offer = new Offer();

/** Shows the plus of the line that is pointed at, wherever on it. A finger that
 * taps a line points at it too. */
const near = ViewPlugin.define(() => {
  let last: Element | null = null;
  return {
    point(view: EditorView, y: number | null) {
      const all = y === null ? [] : [...view.dom.querySelectorAll('.ed-talk .cm-gutterElement')];
      const now = all.find((one) => {
        const { top, bottom } = one.getBoundingClientRect();
        return y !== null && y >= top && y < bottom;
      }) ?? null;
      if (now === last) return;
      last?.removeAttribute('data-near');
      now?.setAttribute('data-near', '');
      last = now;
    },
  };
}, {
  eventObservers: {
    mousemove(event, view) { this.point(view, event.clientY); },
    mouseleave(_event, view) { this.point(view, null); },
  },
});

export function beside({ onComment, onNewComment }: BesideOptions): Extension {
  const talks = onComment || onNewComment;
  return [
    changed, bars, faces, troubles, about, onNewComment ? near : [],
    talks ? gutter({
      class: 'ed-talk',
      markers: (view) => view.state.field(faces),
      lineMarker: (_view, _line, others) => (onNewComment && others.length === 0 ? offer : null),
      domEventHandlers: {
        mousedown(view, block, event) {
          if (!(event.target instanceof Element) || !event.target.closest('button')) return false;
          event.preventDefault();
          let id: string | null = null;
          view.state.field(faces).between(block.from, block.from, (_from, _to, face) => {
            if (face instanceof Face) id = face.id;
          });
          if (id !== null) onComment?.(id);
          else onNewComment?.(view.state.doc.lineAt(block.from).number);
          return true;
        },
      },
    }) : [],
    gutter({ class: 'ed-dots', markers: (view) => view.state.field(troubles).dots }),
    gutter({ class: 'ed-bars', markers: (view) => view.state.field(bars) }),
  ];
}

/** Where each comment is now, after lines moved. */
export function commentLines(state: EditorState): { id: string; line: number }[] {
  const out: { id: string; line: number }[] = [];
  state.field(faces).between(0, state.doc.length, (from, _to, face) => {
    if (face instanceof Face) out.push({ id: face.id, line: state.doc.lineAt(from).number });
  });
  return out;
}
