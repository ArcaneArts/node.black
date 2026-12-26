// Text somebody can read, and type in right where they read it. It saves by
// itself, and what others changed meanwhile comes in.

import { type Answer, beside, type Doing, type Entry, Problem, Unreachable, useAsk, useClient, useGoing } from '@node-black/client';
import { type Editor, type LiveNow, PageChanges, type Quote, sendLeft, TextEditor, weave } from '@node-black/editor';
import { Canvas, Loading, NotHere, Nothing, say } from '@node-black/ui';
import { type ComponentType, type RefObject, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { placeOf } from '../find/place.ts';
import { useMe, useSetup, useVisit } from '../setup.tsx';
import { NodeEmbed } from '../embed/embed.tsx';
import { textHosts } from '../text.tsx';
import { Changes } from './changes.tsx';
import { lettersOf, useLetters } from './letters.ts';
import { connectTo, sendWaiting, WAITING } from './together.ts';
import type { FileVersion } from './versions.ts';

export type TextKind = 'page' | 'rich' | 'code' | 'plain';
export type Saving = 'saved' | 'typing' | 'saving' | 'stuck';

/** So long after the last letter it is saved. */
const REST = 1200;
/** And at least this often while somebody goes on typing. */
const MOST = 10_000;

/** What a text is drawn as in place of its letters, such as the values in a file
 * with settings. The editor stays behind it, so there is one text, one undo, and
 * everybody else who is in it. */
export interface Drawing {
  text: string;
  /** What to change the text with. Null for an older version, and until it is
   * there. */
  editor: Editor | null;
  /** Whether this person may change it. */
  can: boolean;
}

/** Words that a comment is about. `look` is for when nobody said where. */
export interface Marked {
  id: string;
  who: string;
  quote: string;
  at: { from: number; to: number } | null | 'look';
  from: number;
}

export function Words({ node, what, can, past, before, onSaving, onEditor, marks, chosen, onTalk, onQuote, focus = false, onText, onReady, Drawn }: {
  node: Entry;
  what: TextKind;
  can: boolean;
  /** An older version to look at. */
  past: FileVersion | undefined;
  /** The one before that, to show what it changed. */
  before: FileVersion | undefined;
  onSaving: (how: Saving) => void;
  /** Once somebody has put the cursor in it. */
  onEditor: (editor: Editor | null) => void;
  marks: readonly Marked[];
  /** The comment that is open. */
  chosen: string | null;
  onTalk: (id: string) => void;
  /** Somebody wants to comment on what they selected. */
  onQuote?: (it: Quote) => void;
  focus?: boolean;
  onText?: (text: string, typed: boolean) => void;
  /** The editor, once it has the text. */
  onReady?: (editor: Editor | null) => void;
  Drawn?: ComponentType<Drawing> | undefined;
}) {
  const { data: answer, error } = useAsk('read', { ref: node.ref });
  const data = useLetters(what, node.ref, answer);
  const old = useLetters(what, node.ref, useAsk('read', past ? { ref: node.ref, rev: past.rev } : null).data);
  const older = useAsk('read', before ? { ref: node.ref, rev: before.rev } : null).data;
  const client = useClient();
  const visit = useVisit();
  const { origin } = useSetup();
  const folder = node.above.at(-1)?.ref;
  const hosts = useMemo(() => textHosts(client, node, visit, origin), [client, folder, visit, origin]);
  /** Without a lasting connection, and for a file that is too large to share, this
   * window saves it by itself. */
  const [alone, setAlone] = useState(!client.wire.text || node.rev === null || what === 'rich');
  const { editor, change, save } = useSaving(node, what, alone ? data : undefined, onSaving);
  const show = useMemo(() => (what === 'page' ? { kind: 'page' as const, ...hosts } : what === 'rich' ? { kind: 'rich' as const, open: hosts.open } : { kind: what, name: node.name }), [what, hosts, node.name]);
  // What it said when it was opened. After that the editor has it.
  const [start, setStart] = useState(data?.text ?? undefined);
  // Before anything is drawn, or it would say for a moment that it is too large.
  if (start === undefined && typeof data?.text === 'string') setStart(data.text);
  const made = useRef<Editor | null>(null);
  const live = useTogether(node, alone, made, data);
  /** Words that nobody has yet, when it turns out that this window is alone. */
  const owed = useRef(false);
  /** What the editor begins with when it comes back, such as after a look at an
   * older version. */
  const resumed = useRef<string | undefined>(undefined);
  const away = useRef(false);
  if (past) away.current = true;
  else if (away.current) {
    away.current = false;
    resumed.current = made.current?.text;
  }
  const goAlone = useCallback((safe: boolean) => {
    live.alone.current = true;
    owed.current = !safe;
    if (!safe) resumed.current = made.current?.text;
    setAlone(true);
  }, []);
  const [together] = useState(() => ({ connect: connectTo(client, node.ref, () => goAlone(live.safe.current)), keep: client.place(WAITING) }));
  const onLive = (now: LiveNow) => {
    live.safe.current = now.safe;
    if (now.how === 'over' && now.why === 'large') goAlone(now.safe);
    // What the server has on its disk is safe, also before it is in the file.
    else onSaving(now.trouble !== undefined || (now.how === 'over' && !now.safe) ? 'stuck' : now.safe ? 'saved' : 'saving');
  };
  const [ready, setReady] = useState(false);
  // An older version has no editor, and the one of the newest is gone.
  const isPast = past !== undefined;
  useEffect(() => {
    if (!isPast) return;
    setReady(false);
    onReady?.(null);
  }, [isPast]);
  const talks = useMemo(() => {
    // A comment stands at letters of the file, and those of rich text are not
    // the ones that somebody sees.
    if (what === 'rich') return [];
    const text = made.current?.text ?? start ?? '';
    return marks.map(({ id, who, quote, at, from }) => ({ id, who, quote, at: at === 'look' ? placeOf(text, quote, from) : at }));
  }, [marks, ready]);

  /** As long as its text, and the screen scrolls. */
  const flows = what === 'page' || what === 'rich';
  if (past) {
    if (typeof old?.text !== 'string' || (before && !older)) return <Loading />;
    if (Drawn) return <Drawn key={past.rev} text={old.text} editor={null} can={false} />;
    if (what !== 'page' && what !== 'rich' && typeof older?.text === 'string') return <Changes name={node.name} before={older.text} after={old.text} />;
    return (
      <Canvas reason="A page as it looks when it is done" label={`${node.name}, as it was`} tall={!flows}>
        {what === 'page' && typeof older?.text === 'string'
          ? <PageChanges before={older.text} after={old.text} show={hosts} Card={NodeEmbed} />
          : <TextEditor id={`${node.ref}@${past.rev}`} file={old.text} show={show} locked Card={NodeEmbed} />}
      </Canvas>
    );
  }
  if (start === undefined) {
    if (data) return <Nothing title="This is too large to show here">It can be downloaded, and opened with a program on your computer.</Nothing>;
    if (!error) return <Loading />;
    if (error instanceof Unreachable) return <NotHere name={node.name} />;
    return <Nothing title="Could not open this file">{error instanceof Problem ? error.message : 'Try opening it again.'}</Nothing>;
  }
  return (
    <Canvas reason="Text is changed right where it is read" label={node.name} tall={!flows}>
      {Drawn && <Drawn text={start} editor={ready ? made.current : null} can={can} />}
      <div style={{ height: flows ? undefined : '100%', display: Drawn && 'none' }} onFocus={() => can && onEditor(made.current)}>
        <TextEditor
          id={alone ? `${node.ref} alone` : node.ref} file={resumed.current ?? start} show={show} locked={!can} focus={focus} Card={NodeEmbed}
          onSave={alone ? save : saved} {...(!alone && { live: together, onLive })}
          onChange={(one) => { if (alone) change(); onText?.(one.text, true); }}
          onTheirs={(one) => onText?.(one.text, false)}
          onReady={(one) => {
            made.current = one;
            editor.current = one;
            setReady(one !== null);
            onReady?.(one);
            if (!one) return onEditor(null);
            // In something new the cursor is there from the start.
            if (can && one.view.hasFocus) onEditor(one);
            onText?.(one.text, false);
            if (!alone || !owed.current) return;
            owed.current = false;
            change();
            // They are sent from here now.
            void sendLeft(together.keep, node.ref, null).then((left) => (left.how === 'refused' ? left.forget() : undefined));
          }}
          talks={talks} chosenTalk={chosen} onTalk={onTalk} onQuote={what === 'rich' ? undefined : onQuote}
        />
      </div>
    </Canvas>
  );
}

/** The file as text, if it is short and nothing in it gets lost that way. */
function exactly(bytes: Uint8Array): string | null {
  if (bytes.length > 200_000) return null;
  try {
    return new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(bytes);
  } catch {
    return null;
  }
}

/** The server saves it, and the browser must not offer to. */
const saved = () => {};

/** What is left to do when a page closes that several people can write in. */
function useTogether(node: Entry, alone: boolean, made: RefObject<Editor | null>, data: Answer<'read'> | undefined): { safe: RefObject<boolean>; alone: RefObject<boolean> } {
  const client = useClient();
  const safe = useRef(true);
  /** Saved from this window from now on, and by nobody else. */
  const now = useRef(alone);
  const last = useRef(data);
  last.current = data;
  useEffect(() => () => {
    if (now.current) return;
    // What was typed in the last moment is not in the answer yet.
    const text = made.current?.text;
    if (last.current && text !== undefined && text !== last.current.text) client.know('read', { ref: node.ref }, { ...last.current, text });
    void sendWaiting(client, node.ref).catch(() => {});
  }, [client, node.ref]);
  return { safe, alone: now };
}

/** Saves what somebody types, and lets in what others typed. For a window that is
 * alone with a text. */
function useSaving(node: Entry, what: TextKind, data: { text: string | null; rev: number | null } | undefined, onSaving: (how: Saving) => void) {
  const client = useClient();
  const { online } = useGoing();
  const me = useMe();
  const editor = useRef<Editor | null>(null);
  const now = useRef({ node, data, online, onSaving, name: me?.user.name ?? 'mine' });
  now.current = { node, data, online, onSaving, name: me?.user.name ?? 'mine' };
  /** The text the server has, as far as this window knows, and what is not
   * there yet. */
  const kept = useRef<{ rev: number | null; text: string; dirty: boolean; since: number; sending: Doing<'write'> | null; timer: ReturnType<typeof setTimeout> | undefined }>({ rev: null, text: '', dirty: false, since: 0, sending: null, timer: undefined });

  const save = useCallback(() => {
    const [one, k] = [editor.current, kept.current];
    clearTimeout(k.timer);
    if (!one || !k.dirty) return;
    if (k.sending) {
      // While it is on its way the next one waits for its answer. Without a
      // connection this newer one goes in its place.
      if (now.current.online) return;
      k.sending.undo();
    }
    k.dirty = false;
    const text = one.text;
    // As text, what is not sent yet can be read again when somebody comes back.
    const words = exactly(one.bytes);
    const it = words === null
      ? client.do('write', { ref: now.current.node.ref, base: k.rev }, { bytes: new Blob([one.bytes as Uint8Array<ArrayBuffer>]), quiet: true })
      : client.do('write', { ref: now.current.node.ref, base: k.rev, text: words }, { quiet: true });
    k.sending = it;
    now.current.onSaving('saving');
    it.done.then((entry) => {
      if (k.sending !== it) return;
      Object.assign(k, { sending: null, rev: entry.rev, text });
      if (k.dirty) save();
      else now.current.onSaving('saved');
    }, (e: unknown) => {
      if (k.sending !== it) return;
      k.sending = null;
      if (e instanceof Problem && e.wrong.error === 'conflict') void meet(text);
      else {
        k.dirty = true;
        now.current.onSaving('stuck');
        say(e instanceof Error ? `Not saved. ${e.message}` : 'Not saved');
      }
    });
  }, [client]);

  /** Two rich texts cannot be put together by their lines. Then both stay. */
  const blend = what === 'rich' ? () => null : weave;

  /** Somebody else saved first. */
  const meet = useCallback(async (sent: string) => {
    const k = kept.current;
    const { node: on, name } = now.current;
    const theirs = await client.ask('read', { ref: on.ref }).then((all) => (what === 'rich' ? lettersOf(client, on.ref, all) : all)).catch(() => null);
    if (typeof theirs?.text !== 'string') return now.current.onSaving('stuck');
    const mine = editor.current?.text ?? sent;
    const both = blend(k.text, mine, theirs.text);
    Object.assign(k, { text: theirs.text, rev: theirs.rev });
    if (both !== null && editor.current) {
      editor.current.replace(both);
      k.dirty = true;
      return save();
    }
    // The same line, twice. Both stay, side by side.
    const folder = on.above.at(-1)?.ref;
    const copy = folder && (await client.do('create', { in: folder, name: beside(on.name, name), rename: true }, { bytes: new Blob([(editor.current?.bytes ?? mine) as BlobPart]), quiet: true }).done.catch(() => null));
    if (copy) say(`Somebody changed the same line. Yours is beside it, as ${copy.entry.name}`);
    else {
      // No room beside it, so it goes on top. Theirs is in the history.
      await client.do('write', { ref: on.ref }, { bytes: new Blob([(editor.current?.bytes ?? mine) as BlobPart]) }).done.catch(() => {});
      say('Somebody changed the same line. Theirs is in the history');
    }
    if (copy) editor.current?.replace(theirs.text);
    k.dirty = false;
    now.current.onSaving('saved');
  }, [client, save]);

  const change = useCallback(() => {
    const k = kept.current;
    if (!k.dirty) k.since = Date.now();
    k.dirty = true;
    now.current.onSaving('typing');
    clearTimeout(k.timer);
    k.timer = setTimeout(save, Math.max(0, Math.min(REST, k.since + MOST - Date.now())));
  }, [save]);

  // What somebody else saved.
  useEffect(() => {
    const k = kept.current;
    if (typeof data?.text !== 'string' || data.rev === k.rev || k.sending) return;
    if (k.rev === null || !k.dirty) {
      const first = k.rev === null;
      Object.assign(k, { rev: data.rev, text: data.text });
      if (!first) editor.current?.replace(data.text);
      return;
    }
    const both = editor.current && blend(k.text, editor.current.text, data.text);
    // On the same line it meets when this is saved.
    if (both === null || !editor.current) return;
    editor.current.replace(both);
    Object.assign(k, { rev: data.rev, text: data.text });
  }, [data]);

  useEffect(() => {
    const leave = () => { if (document.visibilityState === 'hidden') save(); };
    document.addEventListener('visibilitychange', leave);
    addEventListener('pagehide', save);
    return () => {
      document.removeEventListener('visibilitychange', leave);
      removeEventListener('pagehide', save);
    };
  }, [save]);
  // Whoever leaves may close the window next, and then nothing would wait any more. Here
  // the editor is still there.
  useLayoutEffect(() => save, [save]);
  return { editor, change, save };
}
