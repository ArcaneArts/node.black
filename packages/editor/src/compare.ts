// Two versions of a file: beside each other, or in one column with what is gone
// over what is new. Parts of lines that changed are marked.

import { type Chunk, getChunks, goToNextChunk, goToPreviousChunk, MergeView, unifiedMergeView } from '@codemirror/merge';
import { Compartment, EditorState, type Extension, Text } from '@codemirror/state';
import { EditorView, lineNumbers } from '@codemirror/view';
import './words.css';
import './editor.css';
import { openText } from './bytes.ts';
import { beside, type BesideOptions, type Comment, withComments } from './code/beside.ts';
import { codeLook, speak } from './code/code.ts';
import { finding } from './code/find.ts';

export type Side = 'before' | 'after';

export interface CompareOptions {
  parent: HTMLElement;
  name: string;
  before: string;
  after: string;
  columns: 1 | 2;
  /** Shows only what is near a change. */
  brief?: boolean;
  onComment?: (id: string) => void;
  onNewComment?: (side: Side, line: number) => void;
}

const DIFF = { scanLimit: 500, timeout: 400 };

export class Compare {
  private readonly merge: MergeView | null = null;
  /** The new version. */
  readonly view: EditorView;
  private readonly old: EditorView | null = null;
  private readonly was: Text;

  constructor({ parent, name, before, after, columns, brief = true, onComment, onNewComment }: CompareOptions) {
    parent.classList.add('ed-editor', 'ed-compare');
    const a = openText(before).text;
    const b = openText(after).text;
    this.was = Text.of(a.split('\n'));
    const talk = (side: Side): BesideOptions => ({ ...(onComment ? { onComment } : {}), ...(onNewComment ? { onNewComment: (line: number) => onNewComment(side, line) } : {}) });
    const near = brief ? { collapseUnchanged: { margin: 3, minSize: 6 } } : {};
    const slots = { before: new Compartment(), after: new Compartment() };
    const side = (which: Side, text: string): Extension => [
      slots[which].of([]),
      EditorState.lineSeparator.of('\n'),
      EditorState.readOnly.of(true),
      EditorView.editable.of(false),
      // Read, but still reached with the keyboard.
      EditorView.contentAttributes.of({ tabindex: '0' }),
      codeLook(text, name, true),
      lineNumbers(),
      beside(talk(which)),
      finding,
      EditorView.editorAttributes.of({ class: 'ed-source' }),
    ];
    if (columns === 2) {
      this.merge = new MergeView({
        parent,
        a: { doc: a, extensions: side('before', a) },
        b: { doc: b, extensions: side('after', b) },
        gutter: false,
        diffConfig: DIFF,
        ...near,
      });
      this.view = this.merge.b;
      this.old = this.merge.a;
      speak(this.old, slots.before, name);
    } else {
      this.view = new EditorView({
        parent,
        state: EditorState.create({ doc: b, extensions: [side('after', b), unifiedMergeView({ original: a, mergeControls: false, gutter: false, diffConfig: DIFF, ...near })] }),
      });
    }
    speak(this.view, slots.after, name);
  }

  get changes(): readonly Chunk[] {
    return getChunks(this.view.state)?.chunks ?? [];
  }

  /** How many lines are new and how many are gone. */
  get count(): { added: number; removed: number } {
    const lines = (doc: EditorState['doc'], from: number, to: number) => (from === to ? 0 : doc.lineAt(Math.min(doc.length, to - 1)).number - doc.lineAt(from).number + 1);
    let added = 0;
    let removed = 0;
    for (const { fromA, toA, fromB, toB } of this.changes) {
      added += lines(this.view.state.doc, fromB, toB);
      removed += lines(this.was, fromA, toA);
    }
    return { added, removed };
  }

  comments(all: readonly (Comment & { side: Side })[]): void {
    this.view.dispatch({ effects: withComments(all.filter((one) => one.side === 'after')) });
    this.old?.dispatch({ effects: withComments(all.filter((one) => one.side === 'before')) });
  }

  next(): void {
    goToNextChunk(this.view);
  }

  previous(): void {
    goToPreviousChunk(this.view);
  }

  destroy(): void {
    if (this.merge) this.merge.destroy();
    else this.view.destroy();
  }
}
