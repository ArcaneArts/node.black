// The editor for a comment or a message. Loaded when somebody is about to write,
// so nothing a screen always needs may import this file.

import { history, standardKeymap } from '@codemirror/commands';
import { syntaxHighlighting } from '@codemirror/language';
import { languages } from '@codemirror/language-data';
import { Compartment, EditorSelection, EditorState, type Extension, Prec, Text } from '@codemirror/state';
import { drawSelection, EditorView, keymap, placeholder } from '@codemirror/view';
import { classHighlighter } from '@lezer/highlight';
import './editor.css';
import { clip } from './markdown/clip.ts';
import { COMMANDS, markdown } from './markdown/commands.ts';
import { messageParser } from './markdown/grammar.ts';
import { type Hosts, hosts } from './markdown/hosts.ts';
import { pageKeys, run } from './markdown/keys.ts';
import { markdownLanguage } from './markdown/language.ts';
import { breaking, describe, names } from './markdown/lines.ts';
import { links } from './markdown/links.ts';
import { marks } from './markdown/marks.ts';
import { smallOffers } from './markdown/offer.ts';
import { settled } from './markdown/settle.ts';
import { structure } from './markdown/structure.ts';
import type { WritingProps } from './writing.ts';

const language = markdownLanguage(languages, messageParser);

export interface SmallOptions extends Pick<Hosts, 'find' | 'open' | 'ours' | 'picture' | 'card'> {
  parent: HTMLElement;
  text: string;
  selection: { from: number; to: number };
  /** Asked for each time, so it is always the latest. */
  now: () => WritingProps;
}

/** In code, or at the end of "```js" that is about to become some. */
const inCode = (state: EditorState) => ['code', 'fence'].includes(describe(state, state.doc.lineAt(state.selection.main.head)).kind);

/** What the field is for. It is there while nothing is written. */
const calledBy = (label: string): Extension => [placeholder(label), EditorView.contentAttributes.of({ 'aria-label': label })];

export class SmallEditor {
  readonly view: EditorView;
  private readonly called = new Compartment();

  constructor({ parent, text, selection, now, ...all }: SmallOptions) {
    const { label, suggest, onFiles } = now();
    const signs = Object.keys(suggest ?? {});
    const host: Hosts = {
      ...all,
      languages: [],
      // Asked for again each time, since who is in a channel changes.
      suggest: Object.fromEntries(signs.map((sign) => [sign, (typed: string) => now().suggest?.[sign]?.(typed) ?? []])),
      ...(onFiles ? { files: (files: readonly File[]) => now().onFiles?.(files) } : {}),
    };
    const send = () => {
      now().onSend();
      return true;
    };
    const keys: Extension = Prec.high(keymap.of([
      { key: 'Mod-Enter', run: send },
      {
        key: 'Enter',
        // Code has lines, whatever Enter does elsewhere.
        run: (view) => (now().enter === 'sends' && !inCode(view.state) ? send() : run(COMMANDS.enter)(view)),
        shift: (view) => run(now().enter === 'sends' ? COMMANDS.enter : COMMANDS.softBreak)(view),
      },
      {
        key: 'ArrowUp',
        run: (view) => {
          const { onUp } = now();
          if (!onUp || view.state.doc.length > 0) return false;
          onUp();
          return true;
        },
      },
    ]));
    const fine = matchMedia('(pointer: fine)').matches;
    this.view = new EditorView({
      parent,
      state: EditorState.create({
        doc: Text.of(text.split('\n')),
        selection: EditorSelection.single(selection.from, selection.to),
        extensions: [
          hosts.of(host),
          breaking.of(true),
          language,
          history(),
          names,
          settled,
          structure,
          marks,
          smallOffers,
          keys,
          pageKeys,
          links,
          clip,
          keymap.of(standardKeymap),
          syntaxHighlighting(classHighlighter),
          fine ? drawSelection() : [],
          this.called.of(calledBy(label)),
          EditorView.lineWrapping,
          EditorView.editorAttributes.of({ class: 'ed-page ed-small' }),
          EditorView.contentAttributes.of({ spellcheck: 'true', autocorrect: 'on', autocapitalize: 'sentences', enterkeyhint: now().enter === 'sends' ? 'send' : 'enter' }),
          EditorView.updateListener.of((update) => {
            if (update.docChanged) now().onText(update.state.doc.toString());
          }),
        ],
      }),
    });
  }

  /** After the first comment, the next one is not the first. */
  call(label: string): void {
    this.view.dispatch({ effects: this.called.reconfigure(calledBy(label)) });
  }

  clear(): void {
    this.view.dispatch({ changes: { from: 0, to: this.view.state.doc.length }, selection: { anchor: 0 } });
  }

  /** Puts something else in the place of words that are there, and leaves the
   * cursor where it was among the rest. */
  swap(words: string, by: string): void {
    const { doc, selection } = this.view.state;
    const from = doc.toString().lastIndexOf(words);
    if (from < 0 || words === '') return;
    const to = from + words.length;
    const place = (at: number) => (at <= from ? at : at >= to ? at + by.length - words.length : from + by.length);
    const { anchor, head } = selection.main;
    this.view.dispatch({ changes: { from, to, insert: by }, selection: { anchor: place(anchor), head: place(head) } });
  }

  put(text: string): void {
    const spec = markdown(text)(this.view.state);
    if (spec) this.view.dispatch(spec);
    this.view.focus();
  }
}
