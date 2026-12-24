// The parts of a page that change where its lines are: paragraphs written on
// several lines of the file, tables, and front matter. The editor has to know
// them for the whole file, so after a change only the blocks around it are
// looked at again.

import { syntaxTree } from '@codemirror/language';
import { type EditorState, type Extension, type Range, StateEffect, StateField, type Transaction } from '@codemirror/state';
import { Decoration, type DecorationSet, EditorView, WidgetType } from '@codemirror/view';
import type { SyntaxNode, Tree } from '@lezer/common';
import { describe, isOpenBreak } from './lines.ts';
import { FrontMatter } from './front.ts';
import { TableWidget } from './table.ts';

/** A line break in the file that reads as a space. */
class Space extends WidgetType {
  override eq(): boolean {
    return true;
  }
  override toDOM(): HTMLElement {
    const dom = document.createElement('span');
    dom.textContent = ' ';
    return dom;
  }
  override ignoreEvent(): boolean {
    return false;
  }
}

const space = Decoration.replace({ widget: new Space() });

/** Whether every line break in the file is one on the page, as in a chat. */
export interface Shape {
  breaks: boolean;
}

function between(state: EditorState, tree: Tree, from: number, to: number, { breaks }: Shape): Range<Decoration>[] {
  const out: Range<Decoration>[] = [];
  const { doc } = state;
  tree.iterate({
    from,
    to,
    enter(node) {
      const { name } = node;
      if (name === 'Table') {
        const start = doc.lineAt(node.from);
        out.push(Decoration.replace({ widget: new TableWidget(state, node.from, node.to), block: true }).range(start.from, doc.lineAt(node.to).to));
        return false;
      }
      if (name === 'FrontMatter') {
        if (!state.field(frontOpen, false)) out.push(Decoration.replace({ widget: new FrontMatter(state.sliceDoc(node.from, node.to)), block: true }).range(node.from, node.to));
        return false;
      }
      if (name !== 'Paragraph' && name !== 'Task' && !name.startsWith('Setext')) return !/^(ATXHeading|FencedCode|CodeBlock|HTMLBlock|HorizontalRule|LinkReference)/.test(name);
      if (breaks) return false;
      const first = doc.lineAt(node.from).number;
      const last = doc.lineAt(node.to).number;
      for (let number = first; number < last; number++) {
        const line = doc.line(number);
        // A backslash or two spaces make it a real one.
        if (/(?:^|[^\\])(?:\\\\)*\\$| {2}$/.test(line.text)) continue;
        const next = describe(state, doc.line(number + 1), tree);
        if (next.kind === 'under' || next.kind === 'blank' || isOpenBreak(state, next.line)) continue;
        out.push(space.range(line.from + line.text.trimEnd().length, next.start));
      }
      return false;
    },
  });
  return out;
}

interface Structure {
  tree: Tree;
  decorations: DecorationSet;
}

export const toggleFront = StateEffect.define<boolean>();
export const frontOpen = StateField.define<boolean>({
  create: () => false,
  update: (open, tr) => tr.effects.reduce((value, effect) => (effect.is(toggleFront) ? effect.value : value), open),
});

const blockAt = (tree: Tree, at: number): SyntaxNode | null => {
  const { topNode } = tree;
  return topNode.childBefore(at + 1) ?? topNode.firstChild;
};

function update(shape: Shape, { tree: old, decorations }: Structure, tr: Transaction): Structure {
  const { state } = tr;
  const tree = syntaxTree(state);
  const front = tr.effects.some((effect) => effect.is(toggleFront));
  if (!tr.docChanged && !front) {
    if (tree === old) return { tree, decorations };
    // The parser got further down the file.
    const from = blockAt(old, old.length)?.from ?? 0;
    return { tree, decorations: patched(state, tree, decorations, from, tree.length, shape) };
  }
  let from = front ? 0 : state.doc.length;
  let to = 0;
  tr.changes.iterChangedRanges((fromA, _toA, fromB, toB) => {
    const before = blockAt(old, Math.max(0, tr.startState.doc.lineAt(fromA).from - 1));
    const after = blockAt(tree, Math.max(0, state.doc.lineAt(fromB).from - 1));
    from = Math.min(from, before && before.from < fromA ? tr.changes.mapPos(before.from, -1) : fromB, after?.from ?? fromB);
    to = Math.max(to, toB);
  });
  // Below the change, the first block that was there before in the same place
  // means that everything after it is the same as well.
  const back = tr.changes.invertedDesc;
  let end = Math.max(to, tree.length);
  for (let node = tree.topNode.childAfter(to); node; node = node.nextSibling) {
    if (node.from <= to) continue;
    const was = old.topNode.childAfter(back.mapPos(node.from, 1));
    if (was && was.from === back.mapPos(node.from, 1) && was.name === node.name && was.to - was.from === node.to - node.from) {
      end = node.from - 1;
      break;
    }
  }
  return { tree, decorations: patched(state, tree, decorations.map(tr.changes), from, Math.min(end, state.doc.length), shape) };
}

const patched = (state: EditorState, tree: Tree, decorations: DecorationSet, from: number, to: number, shape: Shape) =>
  decorations.update({ filterFrom: from, filterTo: to, filter: () => false, add: between(state, tree, from, to, shape), sort: true });

export function structure(shape: Shape): Extension {
  const field = StateField.define<Structure>({
    create(state) {
      const tree = syntaxTree(state);
      return { tree, decorations: Decoration.set(between(state, tree, 0, tree.length, shape), true) };
    },
    update: (value, tr) => update(shape, value, tr),
    provide: (self) => [
      EditorView.decorations.from(self, (value) => value.decorations),
      EditorView.atomicRanges.of((view) => view.state.field(self).decorations),
    ],
  });
  return [frontOpen, field];
}
