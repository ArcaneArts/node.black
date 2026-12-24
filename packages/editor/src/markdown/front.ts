// Front matter: the settings some programs keep at the top of a Markdown file.
// Shown as one quiet line that can be opened.

import { type EditorView, WidgetType } from '@codemirror/view';
import { toggleFront } from './structure.ts';

export class FrontMatter extends WidgetType {
  readonly source: string;
  constructor(source: string) {
    super();
    this.source = source;
  }
  override eq(other: FrontMatter): boolean {
    return other.source === this.source;
  }
  override get estimatedHeight(): number {
    return 34;
  }
  override toDOM(view: EditorView): HTMLElement {
    const dom = document.createElement('div');
    dom.className = 'nb-front';
    const open = document.createElement('button');
    open.type = 'button';
    const names = this.source.split('\n').flatMap((line) => /^([^\s:#-][^:]*):/.exec(line)?.[1] ?? []);
    const title = document.createElement('b');
    title.textContent = 'Properties';
    open.append(title, ` ${names.slice(0, 6).join(', ')}${names.length > 6 ? `, and ${names.length - 6} more` : ''}`);
    open.addEventListener('click', () => {
      const start = view.state.doc.line(2).from;
      view.dispatch({ effects: toggleFront.of(true), selection: { anchor: start } });
      view.focus();
    });
    dom.append(open);
    return dom;
  }
  override ignoreEvent(): boolean {
    return true;
  }
}
