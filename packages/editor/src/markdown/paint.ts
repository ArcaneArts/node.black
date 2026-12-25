// Draws a paragraph without an editor, such as a table cell nobody is in.

import type { EditorView } from '@codemirror/view';
import type { Atom, Wrap } from './inline.ts';
import { namesIn } from './lines.ts';
import { LOOKS } from './marks.ts';
import { pictureOf } from './outline.ts';
import { Named, Note, Picture, Quiet } from './widgets.ts';

export function paint(atoms: readonly Atom[], view: EditorView): DocumentFragment {
  const out = document.createDocumentFragment();
  const stack: { wrap: Wrap; dom: HTMLElement }[] = [];
  let text = '';
  const top = () => stack.at(-1)?.dom ?? out;
  const flush = () => {
    if (text) top().append(text);
    text = '';
  };
  for (const atom of atoms) {
    const keep = stack.findIndex(({ wrap }) => !atom.wraps.includes(wrap));
    if (keep >= 0) {
      flush();
      stack.length = keep;
    }
    for (const wrap of atom.wraps) {
      if (stack.some((one) => one.wrap === wrap)) continue;
      flush();
      const tag = wrap.format === 'html' ? (/^<(\w+)/.exec(wrap.open)?.[1] ?? 'span') : 'span';
      const dom = document.createElement(tag);
      dom.className = LOOKS[wrap.format];
      top().append(dom);
      stack.push({ wrap, dom });
    }
    if (atom.kind === 'object') {
      flush();
      top().append(object(atom.src, view));
    } else if (atom.kind === 'hard') {
      flush();
      top().append(document.createElement('br'));
    } else text += atom.show;
  }
  flush();
  return out;
}

function object(src: string, view: EditorView): HTMLElement {
  if (src.startsWith('![')) {
    const { address, words } = pictureOf(src, namesIn(view.state));
    return new Picture(address, words, false).toDOM(view);
  }
  if (src.startsWith('[^')) return new Note(src.slice(2, -1)).toDOM(view);
  if (src.startsWith('[[')) return new Named(src).toDOM(view);
  return new Quiet(src).toDOM();
}
