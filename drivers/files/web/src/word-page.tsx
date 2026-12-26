// A Word file on its pages, to read and to change. It saves by itself, as a new
// version, and never over what somebody else saved in the meantime.

import { type FileVersion, go, useAddress, useMe } from '@node-black/app';
import { beside, type Doing, type Entry, Problem, useAsk, useClient, useGoing } from '@node-black/client';
import { Act, Canvas, listed, Loading, say, Status, Strip } from '@node-black/ui';
import { type Saved, Word, type WordHandle } from '@node-black/word';
import { Copy } from 'lucide-react';
import { type ReactNode, useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import './whole.css';

const TYPE = 'application/vnd.openxmlformats-officedocument.wordprocessingml.document';
/** Saves when they stop typing for this long, and at the latest after that. */
const REST = 800;
const MOST = 10_000;
/** A long file takes a while to put together, and typing waits for that. So the
 * longer it took the last time, the longer it rests. */
const SHARE = 6;
/** Safari cannot move a frame aside, so it is gone the moment somebody leaves.
 * There, the file is taken out of it at every short rest, to have it by then. */
const AHEAD = 'moveBefore' in document.body ? null : 120;
/** What others hear while somebody changes it. */
const EDITING = { editing: true };

/** Copies that were made to be changed. What they lose was said before. */
const COPIES = new Set<string>();

/** What the page around it shows for it. */
export interface Around {
  strip?: ReactNode;
  main?: ReactNode;
  /** At the end of the history. */
  end?: ReactNode;
  place?: unknown;
}

interface Opened {
  rev: number | null;
  bytes: ArrayBuffer;
}

export default function WordPage({ node, can, past, onRefused, onAround }: {
  node: Entry;
  can: boolean;
  /** The version to show, if it is not the newest. */
  past: FileVersion | undefined;
  /** It cannot be shown on pages. */
  onRefused: () => void;
  onAround: (around: Around) => void;
}) {
  const client = useClient();
  const address = useAddress();
  const me = useMe();
  const { online } = useGoing();
  const { data, error } = useAsk('read', past ? null : { ref: node.ref });
  const { data: around } = useAsk('here', past ? null : { ref: node.ref });
  const [file, setFile] = useState<Opened | null>(null);
  const [losses, setLosses] = useState<string[]>([]);
  const [tracks, setTracks] = useState(false);
  const [anyway, setAnyway] = useState(false);
  const [editing, setEditing] = useState(false);
  /** Two versions are being sorted out. For that moment nobody types. */
  const [meeting, setMeeting] = useState(false);
  const [saving, setSaving] = useState<'saved' | 'saving' | 'stuck'>('saved');
  const word = useRef<WordHandle>(null);
  const now = useRef({ node, online, past, onRefused, name: me?.user.name ?? 'mine' });
  now.current = { node, online, past, onRefused, name: me?.user.name ?? 'mine' };
  /** What the server has as far as this window knows, and what is not there.
   * `given` is how many changes are on their way or kept on this device, and
   * `opened` counts the files that were opened here. */
  const kept = useRef<{ rev: number | null; there: boolean; opening: number | null; opened: number; changes: number; given: number; saved: number; since: number; took: number; taking: boolean; sending: Doing<'write'> | null; timer: ReturnType<typeof setTimeout> | undefined; ahead: ReturnType<typeof setTimeout> | undefined; draft: Saved | null; newest: number | null }>({ rev: null, there: false, opening: null, opened: 0, changes: 0, given: 0, saved: 0, since: 0, took: 0, taking: false, sending: null, timer: undefined, ahead: undefined, draft: null, newest: null });

  /** Opens one version. */
  const open = useCallback(async (rev: number | null) => {
    const k = kept.current;
    const turn = (k.opened += 1);
    k.opening = rev;
    try {
      const got = await fetch(client.wire.address({ ref: now.current.node.ref, ...(rev !== null && { rev }) }));
      if (!got.ok) throw new Error(String(got.status));
      const bytes = await got.arrayBuffer();
      // Another one was asked for in the meantime.
      if (k.opened !== turn) return;
      clearTimeout(k.timer);
      Object.assign(k, { rev, there: true, changes: 0, given: 0, saved: 0, draft: null });
      setSaving('saved');
      setFile({ rev, bytes });
    } catch {
      // What is open stays open, whatever happens to the connection. Somebody may
      // be typing in it.
      if (k.opened === turn && !k.there) now.current.onRefused();
    } finally {
      if (k.opened === turn) k.opening = null;
    }
  }, [client]);

  const send = useCallback((bytes: ArrayBuffer, at: number) => {
    const k = kept.current;
    const turn = k.opened;
    k.given = at;
    const it = client.do('write', { ref: now.current.node.ref, base: k.rev }, { bytes: new Blob([bytes], { type: TYPE }), quiet: true });
    k.sending = it;
    it.done.then((entry) => {
      if (k.sending !== it) return;
      k.sending = null;
      // Another version is on the page by now. This one is safe.
      if (k.opened !== turn) return look();
      Object.assign(k, { rev: entry.rev, saved: at });
      if (k.changes > k.saved) save();
      else {
        setSaving('saved');
        look();
      }
    }, (e: unknown) => {
      if (k.sending !== it) return;
      k.sending = null;
      k.given = k.saved;
      if (e instanceof Problem && e.wrong.error === 'conflict') return void meet(bytes, at).finally(() => setMeeting(false));
      setSaving('stuck');
      say(e instanceof Error ? `Not saved. ${e.message}` : 'Not saved');
    });
  }, [client]);

  const save = useCallback(() => {
    const k = kept.current;
    clearTimeout(k.timer);
    if (!word.current || k.changes === k.saved || k.taking) return;
    // While one is on its way the next waits for its answer. Without a
    // connection the newer one goes in its place.
    if (k.sending && now.current.online) return;
    setSaving('saving');
    k.taking = true;
    const began = Date.now();
    word.current.save(k.saved).then((it) => {
      k.taking = false;
      if (!it) return setSaving('saved');
      k.took = Date.now() - began;
      k.sending?.undo();
      send(it.bytes, it.at);
    }, (e: unknown) => {
      k.taking = false;
      setSaving('stuck');
      say(e instanceof Error ? `Not saved. ${e.message}` : 'Not saved');
    });
  }, [send]);

  /** Somebody else saved first. Pages cannot be put together from two, so both
   * stay. */
  const meet = useCallback(async (sent: ArrayBuffer, at: number) => {
    const { node: on, name } = now.current;
    setMeeting(true);
    // With what was typed while it was on its way.
    const mine = (now.current.past ? null : await word.current?.save(at).catch(() => null))?.bytes ?? sent;
    const folder = on.above.at(-1)?.ref;
    const bytes = () => ({ bytes: new Blob([mine], { type: TYPE }), quiet: true });
    const copy = folder && (await client.do('create', { in: folder, name: beside(on.name, name), rename: true }, bytes()).done.catch(() => null));
    if (copy) say(`Somebody else saved this first. Yours is beside it, as ${copy.entry.name}`);
    else {
      // No room beside it, so it goes on top. Theirs is in the history.
      const done = await client.do('write', { ref: on.ref }, bytes()).done.then(() => true, () => false);
      say(done ? 'Somebody else saved this first. Theirs is in the history' : 'Not saved. Somebody else saved this first');
      if (!done) return setSaving('stuck');
    }
    if (now.current.past) return;
    const theirs = await client.wire.run('read', { ref: on.ref }).catch(() => null);
    await open(theirs?.rev ?? null);
  }, [client, open]);

  /** Shows what somebody else saved, unless there is something of ours to save. */
  const look = useCallback(() => {
    const k = kept.current;
    // Right after our own save the answer to an earlier question may still say what
    // was there before it. Only something newer counts.
    if (now.current.past || k.newest === null || (k.rev !== null && k.newest <= k.rev) || k.newest === k.opening || k.sending || k.taking || k.changes > k.saved) return;
    const first = k.rev === null;
    void open(k.newest).then(() => {
      // Such as an old version that they brought back themselves.
      const mine = now.current.node.changed_by?.user?.id === client.me;
      if (!first && !mine && k.rev === k.newest) say('Somebody else changed this. It is up to date again');
    });
  }, [client, open]);

  useEffect(() => {
    const k = kept.current;
    if (!past) {
      // The newest again, after an earlier one.
      k.rev = null;
      return look();
    }
    // Whatever was typed last goes out before another version takes its place.
    const last = can ? word.current?.save(k.given) : undefined;
    clearTimeout(k.timer);
    if (!last) return void open(past.rev);
    void last.then((it) => {
      if (!it) return;
      k.sending?.undo();
      send(it.bytes, it.at);
    }, () => say('The last change was not saved')).then(() => now.current.past && open(now.current.past.rev));
  }, [past?.rev]);
  useEffect(() => {
    kept.current.newest = data?.rev ?? null;
    if (!past) look();
  }, [data?.rev]);
  useEffect(() => { if (error && !kept.current.there) onRefused(); }, [error]);
  // Back again: what could not be sent goes out, and what is new comes in.
  useEffect(() => {
    if (!online) return;
    save();
    look();
  }, [online]);

  const change = useCallback((at: number) => {
    const k = kept.current;
    if (k.changes === k.saved) k.since = Date.now();
    k.changes = at;
    setEditing(true);
    if (AHEAD !== null) {
      clearTimeout(k.ahead);
      const turn = k.opened;
      k.ahead = setTimeout(() => void word.current?.save(k.given).then((it) => { if (it && k.opened === turn) k.draft = it; }, () => {}), Math.max(AHEAD, k.took));
    }
    clearTimeout(k.timer);
    k.timer = setTimeout(save, Math.max(0, Math.min(Math.max(REST, k.took * SHARE), k.since + Math.max(MOST, 2 * k.took * SHARE) - Date.now())));
  }, [save]);

  useEffect(() => {
    // Without a connection it is kept on this device, and nothing is lost.
    const unsaved = () => kept.current.changes > kept.current.given;
    const hide = () => { if (document.visibilityState === 'hidden') save(); };
    // Closing the window right after typing. The browser asks, and saving goes on.
    const close = (e: BeforeUnloadEvent) => { if (unsaved()) { save(); e.preventDefault(); } };
    document.addEventListener('visibilitychange', hide);
    addEventListener('beforeunload', close);
    return () => {
      document.removeEventListener('visibilitychange', hide);
      removeEventListener('beforeunload', close);
    };
  }, [save]);
  // Going somewhere else in the app. The frame saves once more before it goes.
  useLayoutEffect(() => () => {
    const k = kept.current;
    clearTimeout(k.timer);
    clearTimeout(k.ahead);
    const last = word.current?.leave(k.given) ?? Promise.resolve(k.draft && k.draft.at > k.given ? k.draft : null);
    void last.then((it) => {
      if (!it) return;
      k.sending?.undo();
      send(it.bytes, it.at);
    }, () => say('The last change was not saved'));
  }, []);

  const copy = () => {
    const folder = node.above.at(-1)?.ref;
    if (!file || !folder) return;
    client.do('create', { in: folder, name: node.name, rename: true }, { bytes: new Blob([file.bytes], { type: TYPE }), onDone: ({ entry }) => { COPIES.add(entry.ref); go(address(entry)); } });
  };
  const careful = can && !past && losses.length > 0 && !anyway && !COPIES.has(node.ref);
  const others = [...new Map((around ?? []).filter(({ place, user }) => user.id !== me?.user.id && typeof place === 'object' && place !== null && 'editing' in place).map(({ user }) => [user.id, user.name])).entries()];
  const who = others.map(([id]) => id).join(' ');
  useEffect(() => {
    onAround({
      ...(editing && !past && { place: EDITING }),
      ...(careful
        ? {
            strip: <Strip title={`Changing this would lose ${listed(losses)}.`} act={{ label: 'Edit a copy', icon: Copy, does: copy }} />,
            main: <Act do={{ label: 'Edit anyway', does: () => setAnyway(true) }} />,
          }
        : who && !past ? { strip: <Strip who={others.map(([id]) => id)} title={`${listed(others.map(([, name]) => name))} ${others.length > 1 ? 'are' : 'is'} editing this.`}>{can && 'If you both change it, whoever saves second gets a copy beside it.'}</Strip> }
        : tracks && can && !past ? { strip: <Strip tone="quiet" title="This file marks changes in Word.">What you change here is saved without a mark.</Strip> } : {}),
      ...(saving !== 'saved' && !past && { end: <Status live={saving === 'stuck' ? { tone: 'trouble', text: 'Not saved' } : !online ? { tone: 'attention', text: 'Waiting to send' } : { tone: 'quiet', text: 'Saving' }} /> }),
    });
  }, [careful, losses, tracks, who, editing, past, saving, online, can, file]);
  useEffect(() => () => onAround({}), []);

  if (!file) return <Loading />;
  return (
    <Canvas reason="The pages of a Word file, in a frame that can reach nothing" label={node.name} tall>
      <Word
        ref={word} label={node.name} bytes={file.bytes} locked={!can || past !== undefined || careful || meeting}
        onOpened={(lost, marks) => { setLosses(lost); setTracks(marks); }} onRefused={onRefused} onChange={change} onKey={(key) => key === 'save' && save()}
      />
    </Canvas>
  );
}
