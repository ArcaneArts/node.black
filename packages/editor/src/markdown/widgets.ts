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
    const dom = element('span', this.number === null ? 'ed-point ed-bullet' : 'ed-point', this.number ?? '');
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
    const dom = element('span', 'ed-point ed-box');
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
    const dom = element('span', 'ed-rule');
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
    return element('span', 'ed-letter', this.show);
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
    const dom = element('span', 'ed-quiet', this.source.startsWith('<!--') ? '\u2026' : this.source);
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
    const dom = element('sup', 'ed-note', this.label);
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
    const dom = element('span', 'ed-link', this.words);
    dom.role = 'link';
    dom.addEventListener('click', () => view.state.facet(hosts).open?.({ name: this.name }));
    return dom;
  }
}

const NODE = /^node:/;

/** How high each card was the last time. The page only has what is in sight, and
 * without this it would jump whenever one comes back. */
const heights = new Map<string, number>();
function remember(address: string, height: number): void {
  heights.delete(address);
  heights.set(address, height);
  if (heights.size > 500) for (const [first] of heights) { heights.delete(first); break; }
}
/** After that long, a card is as high as it is. */
const PATIENCE = 3000;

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
    return this.wide ? (heights.get(this.address) ?? 280) : -1;
  }
  override toDOM(view: EditorView): HTMLElement {
    const all = view.state.facet(hosts);
    const dom = element('span', this.wide ? 'ed-picture ed-wide' : 'ed-picture');
    const isCard = NODE.test(this.address) && all.card !== undefined;
    dom.addEventListener('click', (event) => {
      // What is pressed inside of a card belongs to the card. Its edge and its name
      // stand for the whole thing.
      if (isCard && event.target !== dom && !(event.target instanceof Element && event.target.closest('[data-embed-name]'))) return;
      const at = view.posAtDOM(dom);
      const to = /^!\[[^\]]*\](?:\((?:<[^>]*>|[^)])*\)|\[[^\]]*\])?/.exec(view.state.sliceDoc(at, at + 4000))?.[0].length ?? 0;
      view.dispatch({ selection: { anchor: at, head: at + to }, userEvent: 'select.pointer' });
    });
    if (NODE.test(this.address) && all.card) {
      dom.classList.add('ed-card');
      const gone = all.card({ address: this.address, words: this.words }, dom);
      const steady = this.wide ? this.keepHeight(dom, view) : () => {};
      this.gone = () => { steady(); gone?.(); };
      return dom;
    }
    void this.load(dom, all, view);
    return dom;
  }
  override destroy(): void {
    this.gone?.();
  }
  /** Holds the room that it took last time until there is something in it. */
  private keepHeight(dom: HTMLElement, view: EditorView): () => void {
    const known = heights.get(this.address) ?? 0;
    if (known > 0) dom.style.minHeight = `${known}px`;
    const free = () => { dom.style.minHeight = ''; };
    const timer = setTimeout(free, PATIENCE);
    const watch = new ResizeObserver(() => {
      const inside = dom.firstElementChild?.getBoundingClientRect().height ?? 0;
      if (inside >= known) free();
      if (inside > 0 && dom.style.minHeight === '') remember(this.address, dom.getBoundingClientRect().height);
      view.requestMeasure();
    });
    watch.observe(dom);
    // What the app draws comes a moment later.
    const come = new MutationObserver(() => { if (dom.firstElementChild) { watch.observe(dom.firstElementChild); come.disconnect(); } });
    come.observe(dom, { childList: true });
    return () => { clearTimeout(timer); watch.disconnect(); come.disconnect(); };
  }
  private async load(dom: HTMLElement, all: Hosts, view: EditorView) {
    const image = document.createElement('img');
    image.alt = this.words;
    image.draggable = false;
    const missing = () => {
      dom.classList.add('ed-missing');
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
    const dom = element('span', 'ed-code-top');
    const pick = element('select', 'ed-pick');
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
    const copy = element('button', 'ed-copy', 'Copy');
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
