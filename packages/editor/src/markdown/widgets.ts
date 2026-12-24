// What stands in for the marks: bullets, numbers, boxes, rules, pictures,
// footnotes, and the line over a piece of code.

import { type EditorView, WidgetType } from '@codemirror/view';
import type { Hosts } from './hosts.ts';
import { hosts } from './hosts.ts';
import { exact } from './settle.ts';

const element = <K extends keyof HTMLElementTagNameMap>(tag: K, className: string, text = ''): HTMLElementTagNameMap[K] => {
  const dom = document.createElement(tag);
  dom.className = className;
  dom.textContent = text;
  return dom;
};

/** The "-" or "1." at the start of an item. */
export class Point extends WidgetType {
  /** Null for a bullet. */
  readonly number: string | null;
  constructor(number: string | null) {
    super();
    this.number = number;
  }
  override eq(other: Point): boolean {
    return other.number === this.number;
  }
  override toDOM(): HTMLElement {
    const dom = element('span', this.number === null ? 'nb-point nb-bullet' : 'nb-point', this.number ?? '');
    dom.ariaHidden = 'true';
    return dom;
  }
  override ignoreEvent(): boolean {
    return false;
  }
}

/** The box of a task. */
export class Box extends WidgetType {
  readonly done: boolean;
  constructor(done: boolean) {
    super();
    this.done = done;
  }
  override eq(other: Box): boolean {
    return other.done === this.done;
  }
  override toDOM(view: EditorView): HTMLElement {
    const dom = element('span', 'nb-point nb-box');
    dom.role = 'checkbox';
    dom.ariaLabel = 'Done';
    this.show(dom, view);
    dom.addEventListener('mousedown', (e) => e.preventDefault());
    dom.addEventListener('click', () => toggleBox(view, view.posAtDOM(dom)));
    return dom;
  }
  override updateDOM(dom: HTMLElement, view: EditorView): boolean {
    this.show(dom, view);
    return true;
  }
  private show(dom: HTMLElement, view: EditorView) {
    dom.ariaChecked = String(this.done);
    dom.ariaDisabled = String(view.state.readOnly);
  }
}

/** Ticks or clears the box on the line at this place. */
export function toggleBox(view: EditorView, at: number): boolean {
  const line = view.state.doc.lineAt(at);
  const found = /^((?:[\s>]|[-+*]\s|\d{1,9}[.)]\s)*\[)([ xX])\]/.exec(line.text);
  if (!found || view.state.readOnly) return false;
  const from = line.from + (found[1] ?? '').length;
  view.dispatch({ changes: { from, to: from + 1, insert: found[2] === ' ' ? 'x' : ' ' }, userEvent: 'input.check', annotations: exact.of(true) });
  return true;
}

export class Rule extends WidgetType {
  override eq(): boolean {
    return true;
  }
  override toDOM(): HTMLElement {
    const dom = element('span', 'nb-rule');
    dom.role = 'separator';
    return dom;
  }
  override ignoreEvent(): boolean {
    return false;
  }
}

/** A character the file writes another way, such as "&amp;". */
export class Letter extends WidgetType {
  readonly show: string;
  constructor(show: string) {
    super();
    this.show = show;
  }
  override eq(other: Letter): boolean {
    return other.show === this.show;
  }
  override toDOM(): HTMLElement {
    return element('span', 'nb-letter', this.show);
  }
  override ignoreEvent(): boolean {
    return false;
  }
}

/** A mark that means nothing to a reader, such as a comment in the file. */
export class Quiet extends WidgetType {
  readonly source: string;
  constructor(source: string) {
    super();
    this.source = source;
  }
  override eq(other: Quiet): boolean {
    return other.source === this.source;
  }
  override toDOM(): HTMLElement {
    const dom = element('span', 'nb-quiet', this.source.startsWith('<!--') ? '\u2026' : this.source);
    dom.title = this.source;
    return dom;
  }
  override ignoreEvent(): boolean {
    return false;
  }
}

/** The small number that points at a footnote. */
export class Note extends WidgetType {
  readonly label: string;
  constructor(label: string) {
    super();
    this.label = label;
  }
  override eq(other: Note): boolean {
    return other.label === this.label;
  }
  override toDOM(view: EditorView): HTMLElement {
    const dom = element('sup', 'nb-note', this.label);
    dom.title = 'Footnote';
    dom.addEventListener('click', () => {
      const { doc } = view.state;
      const start = `[^${this.label}]:`;
      for (let number = 1; number <= doc.lines; number++) {
        const line = doc.line(number);
        if (!line.text.startsWith(start)) continue;
        view.dispatch({ selection: { anchor: line.to }, userEvent: 'select', scrollIntoView: true });
        view.focus();
        return;
      }
    });
    return dom;
  }
}

/** "[[Name]]", a link that says what a thing is called and not where it is. */
export class Named extends WidgetType {
  readonly name: string;
  readonly words: string;
  constructor(source: string) {
    super();
    const [name = '', words = ''] = source.slice(2, -2).split('|');
    this.name = name.trim();
    this.words = words.trim() || this.name;
  }
  override eq(other: Named): boolean {
    return other.name === this.name && other.words === this.words;
  }
  override toDOM(view: EditorView): HTMLElement {
    const dom = element('span', 'nb-link', this.words);
    dom.role = 'link';
    dom.addEventListener('click', () => view.state.facet(hosts).open?.({ name: this.name }));
    return dom;
  }
}

const NODE = /^node:/;

/** A picture, or a node shown as a card. */
export class Picture extends WidgetType {
  readonly address: string;
  readonly words: string;
  /** Whether it is alone in its paragraph. */
  readonly wide: boolean;
  private gone: (() => void) | null = null;
  constructor(address: string, words: string, wide: boolean) {
    super();
    this.address = address;
    this.words = words;
    this.wide = wide;
  }
  override eq(other: Picture): boolean {
    return other.address === this.address && other.words === this.words && other.wide === this.wide;
  }
  override get estimatedHeight(): number {
    return this.wide ? 280 : -1;
  }
  override toDOM(view: EditorView): HTMLElement {
    const all = view.state.facet(hosts);
    const dom = element('span', this.wide ? 'nb-picture nb-wide' : 'nb-picture');
    dom.addEventListener('click', () => {
      const at = view.posAtDOM(dom);
      const to = /^!\[[^\]]*\](?:\((?:<[^>]*>|[^)])*\)|\[[^\]]*\])?/.exec(view.state.sliceDoc(at, at + 4000))?.[0].length ?? 0;
      view.dispatch({ selection: { anchor: at, head: at + to }, userEvent: 'select.pointer' });
    });
    if (NODE.test(this.address) && all.card) {
      dom.classList.add('nb-card');
      this.gone = all.card({ address: this.address, words: this.words }, dom) ?? null;
      return dom;
    }
    void this.load(dom, all, view);
    return dom;
  }
  override destroy(): void {
    this.gone?.();
  }
  private async load(dom: HTMLElement, all: Hosts, view: EditorView) {
    const image = document.createElement('img');
    image.alt = this.words;
    image.draggable = false;
    const missing = () => {
      dom.classList.add('nb-missing');
      dom.replaceChildren(this.words || 'Picture');
      dom.title = this.address;
      view.requestMeasure();
    };
    image.addEventListener('load', () => view.requestMeasure());
    image.addEventListener('error', missing);
    const source = await (all.picture ? all.picture(this.address) : null);
    if (source === null) return missing();
    image.src = source;
    dom.append(image);
  }
}

/** The line over a piece of code: its language, and a way to copy it. */
export class CodeTop extends WidgetType {
  readonly language: string;
  readonly locked: boolean;
  constructor(language: string, locked: boolean) {
    super();
    this.language = language;
    this.locked = locked;
  }
  override eq(other: CodeTop): boolean {
    return other.language === this.language && other.locked === this.locked;
  }
  override toDOM(view: EditorView): HTMLElement {
    const all = view.state.facet(hosts);
    const dom = element('span', 'nb-code-top');
    const pick = element('select', 'nb-pick');
    pick.ariaLabel = 'Language';
    pick.disabled = this.locked;
    const names = [...new Set(['', ...(this.language ? [this.language] : []), ...all.languages])];
    for (const name of names) pick.append(new Option(name || 'Plain text', name, false, name === this.language));
    pick.addEventListener('change', () => {
      const line = view.state.doc.lineAt(view.posAtDOM(dom));
      const fence = /^(.*?(?:`{3,}|~{3,}))\s*(\S*)/.exec(line.text);
      if (!fence) return;
      const from = line.from + (fence[1] ?? '').length;
      view.dispatch({ changes: { from, to: line.from + fence[0].length, insert: pick.value }, userEvent: 'input.format', annotations: exact.of(true) });
      view.focus();
    });
    const copy = element('button', 'nb-copy', 'Copy');
    copy.type = 'button';
    copy.addEventListener('click', () => {
      const code: string[] = [];
      const { doc } = view.state;
      const start = doc.lineAt(view.posAtDOM(dom));
      const mark = /(`{3,}|~{3,})/.exec(start.text)?.[1] ?? '```';
      const lead = start.text.indexOf(mark);
      for (let number = start.number + 1; number <= doc.lines; number++) {
        const { text } = doc.line(number);
        if (text.trim().replace(/^[>\s]+/, '').startsWith(mark)) break;
        code.push(text.slice(Math.min(lead, text.length - text.trimStart().length)));
      }
      void navigator.clipboard.writeText(code.join('\n')).then(() => {
        copy.textContent = 'Copied';
        setTimeout(() => (copy.textContent = 'Copy'), 1500);
      });
    });
    dom.append(pick, copy);
    return dom;
  }
}
