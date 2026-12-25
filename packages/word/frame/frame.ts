// Runs in the frame, and is all that ever reads the file in the browser. It has
// no address of its own, so it cannot reach the app, its cookies or its storage,
// and its policy lets it load nothing. Fonts come over the line, by name.

import type { EditorCommand } from '@docx-editor.dev/core/contracts/editor';
import { createDocxEditor, type DocxEditorInstance } from '@docx-editor.dev/core/editor';
import { setHarfBuzzWasmUrl } from '@docx-editor.dev/core/layout';
import styles from '@docx-editor.dev/core/styles/editor.css?inline';
import { packagedFonts } from '@docx-editor.dev/fonts';
import type { Command, FromFrame, Mark, Now, Refused, ToFrame } from '../src/line.ts';
import { Original } from '../src/keep/keep.ts';
import own from './frame.css?inline';

const sheet = document.createElement('style');
sheet.textContent = styles + own;
document.head.append(sheet);
// Their style sheet draws the paper inside these two.
const desk = document.createElement('main');
desk.className = 'docx-editor';
const paper = document.createElement('div');
paper.className = 'docx-paginated-surface';
const page = document.createElement('div');
paper.append(page);
desk.append(paper);
document.body.append(desk);

let line: MessagePort | undefined;
const say = (message: FromFrame, moves: Transferable[] = []) => line?.postMessage(message, moves);

/** Files of ours that were asked for, by name. The app has a list, and answers
 * for nothing else. */
const waiting = new Map<string, ((bytes: ArrayBuffer | null) => void)[]>();
const asset = (name: string) => new Promise<ArrayBuffer | null>((done) => {
  const had = waiting.get(name);
  if (had) return void had.push(done);
  waiting.set(name, [done]);
  say({ say: 'asset', name });
});
// Whatever asks for a file, in our code or in theirs, asks the app.
globalThis.fetch = async (input) => {
  const name = (input instanceof Request ? input.url : String(input)).split('/').at(-1) ?? '';
  const bytes = await asset(name);
  if (!bytes) return new Response(null, { status: 404 });
  return new Response(bytes, { headers: { 'content-type': name.endsWith('.wasm') ? 'application/wasm' : 'font/ttf' } });
};
setHarfBuzzWasmUrl('https://frame.invalid/harfbuzz.wasm');

let editor: DocxEditorInstance | undefined;
let original: Original | undefined;
let changes = 0;
const MARKS: readonly Mark[] = ['bold', 'italic', 'underline', 'strike'];
/** Offered in every file that has them. */
const COMMON = /^(?:normal|title|heading [1-3])$/i;
const LISTS = { bullets: 'bullet', numbers: 'ordered' } as const;

function commandsOf(command: Exclude<Command, { do: 'picture' }>): EditorCommand {
  switch (command.do) {
    case 'mark': return { type: 'toggleMark', mark: command.mark };
    case 'list': return { type: 'toggleList', kind: LISTS[command.kind] };
    case 'style': return { type: 'setParagraphStyle', styleId: command.id };
    case 'link': return command.href === null ? { type: 'removeHyperlink' } : { type: 'insertHyperlink', href: command.href };
    case 'table': return { type: 'insertTable', rows: command.rows, cols: command.columns };
    case 'row': return command.how === 'add' ? { type: 'insertRow', where: 'below' } : { type: 'deleteRow' };
    case 'column': return command.how === 'add' ? { type: 'insertColumn', where: 'right' } : { type: 'deleteColumn' };
    case 'undo': return { type: 'undo' };
    case 'redo': return { type: 'redo' };
  }
}

const TRIES: Readonly<Record<string, Exclude<Command, { do: 'picture' }>>> = {
  'mark': { do: 'mark', mark: 'bold' }, 'list': { do: 'list', kind: 'bullets' }, 'link': { do: 'link', href: 'https://example.com' }, 'table': { do: 'table', rows: 2, columns: 2 },
};

function now(on: DocxEditorInstance): Now {
  const shot = on.snapshot();
  const look = on.getSelectionFormatting();
  const active = (command: Exclude<Command, { do: 'picture' }>) => on.isActive(commandsOf(command));
  return {
    marks: MARKS.filter((mark) => active({ do: 'mark', mark })),
    list: active({ do: 'list', kind: 'bullets' }) ? 'bullets' : active({ do: 'list', kind: 'numbers' }) ? 'numbers' : null,
    style: look?.styleId ?? null,
    link: on.can({ type: 'removeHyperlink' }).ok,
    inTable: on.getSelectedTable() !== null,
    chosen: !shot.selectionCollapsed,
    undo: shot.canUndo ?? false,
    redo: shot.canRedo ?? false,
    cannot: Object.entries(TRIES).flatMap(([name, command]) => (on.can(commandsOf(command)).ok ? [] : [name])),
  };
}

let telling = 0;
function tell() {
  cancelAnimationFrame(telling);
  telling = requestAnimationFrame(() => editor && say({ say: 'now', now: now(editor) }));
}

/** Paper in its real size, or smaller if the widest page would not fit. */
function fit() {
  if (!editor?.surface) return;
  const zoom = editor.getZoom();
  const sides = paper.offsetWidth - page.offsetWidth;
  const next = Math.min(1, Math.max(0.3, (desk.clientWidth - sides) / (page.offsetWidth / zoom)));
  if (Number.isFinite(next) && Math.abs(next - zoom) > 0.005) editor.setZoom(next);
}
new ResizeObserver(fit).observe(desk);

function whyNot(error: unknown): Refused {
  const said = `${typeof error === 'object' && error !== null && 'code' in error ? String(error.code) : ''} ${String(error)}`;
  return /password/i.test(said) ? 'password' : /limit|large|deep/i.test(said) ? 'large' : /legacy/i.test(said) ? 'old' : 'damaged';
}

async function open(bytes: ArrayBuffer, locked: boolean) {
  editor?.destroy();
  page.replaceChildren();
  changes = 0;
  try {
    original = new Original(new Uint8Array(bytes));
    const mine = createDocxEditor({
      container: page, document: new Uint8Array(bytes), mode: 'view',
      fonts: packagedFonts({ fetcher: globalThis.fetch }),
    });
    editor = mine;
    await opened(mine);
    fit();
    // Saved once before anybody touches it. What is missing then is what would
    // get lost, whatever it is, and nobody has to have thought of it before.
    const losses = original.losses(new Uint8Array(await mine.save()));
    if (editor !== mine) return;
    mine.setMode(locked ? 'view' : 'edit');
    mine.on('change', () => { changes += 1; say({ say: 'changed', at: changes }); tell(); });
    mine.on('selectionChange', tell);
    const styles = mine.getDocumentStyles().filter((one) => one.type === 'paragraph' && !one.hidden && !one.semiHidden && (one.quickStyle || COMMON.test(one.name))).map(({ styleId, name }) => ({ id: styleId, name }));
    say({ say: 'opened', losses, tracks: original.tracks, styles });
    tell();
  } catch (error) {
    console.info('It cannot be opened', error);
    say({ say: 'refused', why: whyNot(error) });
  }
}

/** Waits until the pages are there, or it says why not. */
function opened(on: DocxEditorInstance): Promise<void> {
  return new Promise((done, fail) => {
    const stops: (() => void)[] = [];
    const look = () => {
      if (editor !== on) {
        // Another file took its place.
        for (const stop of stops) stop();
        return;
      }
      const shot = on.snapshot();
      if (shot.isLoading || shot.isOpening || !on.surface) return;
      for (const stop of stops) stop();
      done();
    };
    stops.push(on.on('error', (error) => { for (const stop of stops) stop(); fail(error); }), on.on('selectionChange', look));
    const timer = setInterval(look, 30);
    stops.push(() => clearInterval(timer));
    look();
  });
}

async function run(command: Command) {
  const on = editor;
  if (!on) return;
  if (command.do === 'picture') {
    // It is unpacked first, which takes a moment.
    const { bytes, mime, wide, high, name } = command;
    const done = await on.executeImageCommand({ type: 'insertImage', data: new Uint8Array(bytes), mime, widthPoints: wide, heightPoints: high, description: name });
    if (!done.ok) console.info('The picture did not go in', done);
  } else on.exec(commandsOf(command));
  on.focus();
  tell();
}

async function save(id: number, had: number) {
  const at = changes;
  if (at <= had) return say({ say: 'saved', id, at, bytes: null });
  try {
    if (!editor || !original) throw new Error('nothing is open');
    const bytes = original.mend(new Uint8Array(await editor.save()));
    const out = bytes.slice().buffer as ArrayBuffer;
    say({ say: 'saved', id, at, bytes: out }, [out]);
  } catch (error) {
    say({ say: 'not-saved', id, why: String(error) });
  }
}

function hear(message: ToFrame) {
  switch (message.say) {
    case 'open': return void open(message.bytes, message.locked);
    case 'lock': editor?.setMode(message.locked ? 'view' : 'edit'); return tell();
    case 'run': return void run(message.command);
    case 'save': return void save(message.id, message.had);
    case 'asset': {
      const all = waiting.get(message.name) ?? [];
      waiting.delete(message.name);
      for (const one of all) one(message.bytes);
    }
  }
}

addEventListener('message', (event) => {
  // The first word comes from the app around it, with the line for all others.
  if (line || event.source !== parent || !event.ports[0]) return;
  line = event.ports[0];
  line.onmessage = ({ data }: MessageEvent<ToFrame>) => hear(data);
  say({ say: 'ready' });
});
addEventListener('keydown', (event) => {
  if (!(event.metaKey || event.ctrlKey) || event.altKey || event.shiftKey) return;
  const key = { s: 'save', k: 'find' }[event.key.toLowerCase()] as 'save' | 'find' | undefined;
  if (!key) return;
  event.preventDefault();
  event.stopPropagation();
  say({ say: 'key', key });
}, true);
// No address leads out of here, and none may replace the page.
addEventListener('click', (event) => { if (event.target instanceof Element && event.target.closest('a')) event.preventDefault(); }, true);
// Now it listens. Nothing about the file is in this.
parent.postMessage('word-frame', '*');
