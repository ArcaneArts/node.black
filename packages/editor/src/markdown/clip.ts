// Copy and paste. What leaves the page is offered three ways: as Markdown for
// another page here, as HTML for mail and documents, and as plain words.

import { EditorState, type Extension, Text } from '@codemirror/state';
import { EditorView } from '@codemirror/view';
import { fromHtml, fromText } from './fromhtml.ts';
import { type Found, hosts } from './hosts.ts';
import { toHtml } from './html.ts';
import { compose, linkTo, read, shown } from './inline.ts';
import { insertBlock } from './blocks.ts';
import { closed, link, markdown } from './commands.ts';
import { linked } from './offer.ts';
import { exact } from './settle.ts';
import { definedIn, describe, flatAt, type LineInfo, sameLead, toFlat, top } from './lines.ts';

const OURS = 'text/markdown';

/** What is selected as a small file of its own, with its marks in pairs. */
export function selected(state: EditorState): string {
  const { from, to } = state.selection.main;
  if (from === to) return '';
  const { doc } = state;
  const a = describe(state, doc.lineAt(from));
  const b = describe(state, doc.lineAt(to));
  const defined = definedIn(state);
  const part = (info: LineInfo, start: number, end: number): string | null => {
    const flat = flatAt(state, info);
    if (!flat) return null;
    const first = toFlat(flat, start);
    const last = end >= (flat.parts.at(-1)?.to ?? 0) ? flat.text.length : toFlat(flat, end);
    return compose(read(flat.text, defined).filter((atom) => atom.at >= first && atom.at < last), defined).written.text;
  };
  const first = top(state, a);
  const last = top(state, b);
  if (first.line.from === last.line.from) return part(a, from, to) ?? doc.sliceString(from, to);
  const start = part(a, from, doc.length);
  const whole = start !== null && from <= (flatAt(state, a)?.parts[0]?.from ?? 0);
  // A block that is selected from its start stays a heading or an item.
  const lead = whole ? doc.sliceString(first.line.from, first.start) : '';
  const middleFrom = start === null ? from : doc.lineAt(first.leaf?.to ?? first.line.to).to;
  const end = part(b, last.line.from, to);
  const middleTo = end === null ? to : last.start;
  const text = `${start === null ? '' : lead + start}${doc.sliceString(middleFrom, Math.max(middleFrom, middleTo))}${end ?? ''}`;
  return unquoted(text, a.quotes > 0 && !whole ? sameLead(state, first) : '');
}

/** Part of a quote is not a quote. */
const unquoted = (text: string, lead: string) => (lead.includes('>') ? text.split('\n').map((line) => (line.startsWith(lead) ? line.slice(lead.length) : line.replace(/^>\s?$/, ''))).join('\n') : text);

const pageOf = (state: EditorState, text: string) => state.update({ changes: { from: 0, to: state.doc.length, insert: Text.of(text.split('\n')) }, selection: { anchor: 0 }, filter: false }).state;

/** A page as plain words, for places that know nothing else. */
export function toWords(state: EditorState): string {
  const out: string[] = [];
  const { doc } = state;
  for (let number = 1; number <= doc.lines; number++) {
    const info = describe(state, doc.line(number));
    if (info.kind === 'under' || info.kind === 'fence' || info.kind === 'front') continue;
    if (info.kind === 'blank') {
      if (out.at(-1) !== '') out.push('');
      continue;
    }
    if ((info.kind === 'words' || info.kind === 'heading') && info.leaf && !info.first) continue;
    const item = info.items.at(-1);
    const mark = item?.starts ? `${'  '.repeat(info.items.length - 1)}${item.ordered ? doc.sliceString(item.mark.from, item.mark.to) : '-'} ` : '';
    const flat = flatAt(state, info);
    if (info.kind === 'table' && /^[\s>|:-]+$/.test(info.line.text)) continue;
    out.push(mark + (flat ? shown(read(flat.text, definedIn(state))) : info.kind === 'table' ? info.line.text.replace(/^\s*\||\|\s*$/g, '').split(/(?<!\\)\|/).map((cell) => cell.trim()).join('\t') : doc.sliceString(info.start, info.line.to)));
  }
  return out.join('\n').trim();
}

const ADDRESS = /^(?:https?:\/\/|mailto:|node:)\S+$/;

function paste(view: EditorView, data: DataTransfer): boolean {
  const { state } = view;
  const files = [...data.files];
  const html = data.getData('text/html');
  const plain = data.getData('text/plain');
  const ours = data.getData(OURS);
  const { kind } = describe(state, state.doc.lineAt(state.selection.main.from));
  if (kind === 'code' || kind === 'raw') return put(view, plain);
  // Word and browsers offer a picture of the words as well. The words are better.
  if (files.length > 0 && !plain.trim() && addFiles(view, files)) return true;
  if (ours) return put(view, ours);
  const address = plain.trim();
  if (ADDRESS.test(address)) {
    const found = state.facet(hosts).ours?.(address);
    if (found) return named(view, address, found);
  }
  if (ADDRESS.test(address) && !state.selection.main.empty) {
    const spec = link(plain.trim())(state);
    if (spec) view.dispatch(spec);
    return true;
  }
  const code = data.getData('vscode-editor-data');
  if (code && plain.includes('\n')) return put(view, `\`\`\`${/"mode":"([\w-]+)"/.exec(code)?.[1] ?? ''}\n${plain.replace(/\n$/, '')}\n\`\`\``);
  if (html && !code) {
    const text = fromHtml(html);
    if (text) return put(view, text);
  }
  return put(view, fromText(plain));
}

/** One of our own addresses becomes a link with the name of what it leads to. The
 * address is there until the name is known, and stays if there is none. */
function named(view: EditorView, address: string, found: Promise<Found | null>): boolean {
  const { from, to } = view.state.selection.main;
  const words = view.state.sliceDoc(from, to);
  if (from === to) view.dispatch({ ...view.state.replaceSelection(address), annotations: exact.of(true), userEvent: 'input.paste', scrollIntoView: true });
  void found.catch(() => null).then((one) => {
    const { state } = view;
    if (from < to) {
      const spec = state.sliceDoc(from, to) === words ? link(one?.address ?? address)(state.update({ selection: { anchor: from, head: to } }).state) : null;
      if (spec) view.dispatch(spec);
      return;
    }
    // Somebody may have typed in front of it meanwhile.
    const at = [from, state.doc.toString().indexOf(address)].find((place) => place >= 0 && state.sliceDoc(place, place + address.length) === address);
    if (!one || at === undefined) return;
    const { head } = state.selection.main;
    const spec = linked(state, one, at, at + address.length);
    view.dispatch(head === at + address.length ? spec : { ...spec, selection: state.selection.map(state.changes(spec.changes ?? []), 1), scrollIntoView: false });
  });
  return true;
}

function put(view: EditorView, text: string): boolean {
  if (!text) return true;
  const spec = markdown(text)(view.state);
  if (spec) view.dispatch({ ...spec, scrollIntoView: true });
  return true;
}

/** Keeps files with the help of the program around the editor, and shows them here. */
export function addFiles(view: EditorView, files: readonly File[]): boolean {
  const { add, files: take } = view.state.facet(hosts);
  if (view.state.readOnly) return false;
  if (take) {
    take(files);
    return true;
  }
  if (!add) return false;
  for (const file of files) {
    void add(file).then(({ address, words }) => {
      if (!view.dom.isConnected) return;
      const { open, close } = linkTo(address);
      const picture = file.type.startsWith('image/');
      view.dispatch(closed((state) => insertBlock(state, `${picture ? '!' : ''}${open}${words.replace(/[[\]\n]/g, ' ')}${close}`))(view.state) ?? {});
    });
  }
  return true;
}

const copy = (cut: boolean) => (event: ClipboardEvent, view: EditorView): boolean => {
  const { state } = view;
  if (state.selection.main.empty || !event.clipboardData) return false;
  const { kind } = describe(state, state.doc.lineAt(state.selection.main.from));
  const text = selected(state);
  event.preventDefault();
  if (kind === 'code' && describe(state, state.doc.lineAt(state.selection.main.to)).kind === 'code') event.clipboardData.setData('text/plain', text);
  else {
    const alone = pageOf(state, text);
    event.clipboardData.setData('text/plain', toWords(alone));
    event.clipboardData.setData('text/html', toHtml(text));
    event.clipboardData.setData(OURS, text);
  }
  if (cut && !state.readOnly) view.dispatch({ ...state.replaceSelection(''), userEvent: 'delete.cut', scrollIntoView: true });
  return true;
};

export const clip: Extension = EditorView.domEventHandlers({
  copy: copy(false),
  cut: copy(true),
  paste(event, view) {
    if (!event.clipboardData || view.state.readOnly) return false;
    event.preventDefault();
    return paste(view, event.clipboardData);
  },
  drop(event, view) {
    const files = [...(event.dataTransfer?.files ?? [])];
    // Something of ours that is dragged in, such as from a list or a link.
    const address = (event.dataTransfer?.getData('text/uri-list') || event.dataTransfer?.getData('text/plain') || '').trim().split('\n')[0]?.trim() ?? '';
    const at = view.posAtCoords({ x: event.clientX, y: event.clientY });
    const { kind } = describe(view.state, view.state.doc.lineAt(at ?? 0));
    const ours = files.length === 0 && ADDRESS.test(address) && !view.state.readOnly && kind !== 'code' && kind !== 'raw' ? view.state.facet(hosts).ours?.(address) : null;
    if (files.length === 0 && !ours) return false;
    event.preventDefault();
    if (at !== null) view.dispatch({ selection: { anchor: at }, userEvent: 'select' });
    if (ours) {
      view.focus();
      return named(view, address, ours);
    }
    return addFiles(view, files);
  },
});
