// Writing: a draft that keeps itself, in a corner, under what it answers or as
// the whole page.

import { type Client, type Entry, newId, type NodeRecord, Problem, useClient, useRecords, useSignals } from '@node-black/client';
import { type Acts, type LetterFile, Letter as Paper, type LetterSize, type LetterText, type Live, type Reachable, readAddresses, say, useWords, writeAddress } from '@node-black/ui';
import { Clock, Trash2 } from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { askWhen } from './ask.tsx';
import { orWaits } from './do.ts';
import { personOf } from './model.ts';
import { textPage } from './page.ts';
import { type Sender, signedBy } from './senders.ts';
import { soon } from './when.ts';
import { Framed } from './frame.tsx';

/** A draft that is open. */
export interface Draft {
  inbox: Entry;
  id: string;
  text: LetterText;
  /** What it answers, and how. */
  answers?: string | undefined;
  how?: 'reply' | 'all' | 'forward' | undefined;
  thread?: string | undefined;
  files: readonly (LetterFile & { blob?: string })[];
  /** Made on this device, so the server does not have it yet. */
  fresh?: true;
}

const texts = (value: unknown): string[] => (Array.isArray(value) ? value.filter((one): one is string => typeof one === 'string') : []);

/** Reads a draft the way it is kept. */
export function draftOf(inbox: Entry, id: string, fields: NodeRecord['fields'], thread?: string): Draft {
  const people = (field: string) => texts(fields[field]).flatMap(readAddresses);
  const names = texts(fields.names);
  const how = fields.how;
  return {
    inbox, id, thread,
    text: { to: people('to'), cc: people('cc'), bcc: people('bcc'), from: typeof fields.from === 'string' ? fields.from : undefined, subject: typeof fields.subject === 'string' ? fields.subject : '', text: typeof fields.text === 'string' ? fields.text : '' },
    answers: typeof fields.answers === 'string' ? fields.answers : undefined,
    how: how === 'reply' || how === 'all' || how === 'forward' ? how : undefined,
    files: texts(fields.files).map((blob, i) => ({ id: `${blob}-${i}`, blob, name: names[i] ?? 'file' })),
  };
}

export const emptyDraft = (inbox: Entry, signature = ''): Draft => ({ inbox, id: newId(), text: { to: [], cc: [], bcc: [], subject: '', text: signature && `\n\n${signature}` }, files: [] });

/** What the driver keeps of it. */
export const fieldsOf = ({ text, answers, how, files }: Draft): Record<string, unknown> => ({
  to: text.to.map(writeAddress), cc: text.cc.map(writeAddress), bcc: text.bcc.map(writeAddress), from: text.from ?? null,
  subject: text.subject, text: text.text, files: files.flatMap((one) => one.blob ?? []), names: files.flatMap((one) => (one.blob ? [one.name] : [])),
  ...(answers !== undefined && { answers, how: how ?? 'reply', quote: true }),
});

const isEmpty = ({ text, files, answers }: Draft): boolean => answers === undefined && files.length === 0 && text.to.length + text.cc.length + text.bcc.length === 0 && text.subject === '' && text.text.trim() === '';

const save = (client: Client, draft: Draft) => client.do('call', { ref: draft.inbox.ref, action: 'save_draft', input: { id: draft.id, ...fieldsOf(draft) } }, { waits: true, quiet: true });

export function Write({ draft: start, senders: all, as, onSize, onClose }: {
  draft: Draft;
  /** Every address this person can write from, in all of their inboxes. */
  senders: readonly Sender[];
  as: LetterSize;
  onSize: (as: LetterSize) => void;
  onClose: () => void;
}) {
  const client = useClient();
  const words = useWords();
  const [draft, setDraft] = useState(start);
  const [state, setState] = useState<Live | undefined>();
  const [busy, setBusy] = useState(false);
  const now = useRef(draft);
  now.current = draft;
  const saved = useRef(start.fresh ? '' : JSON.stringify(fieldsOf(start)));
  /** What waits for a connection. The next one takes its place. */
  const waits = useRef<(() => void) | undefined>(undefined);
  const { inbox } = draft;
  const { records: known } = useRecords(inbox.ref, { kind: 'person', only: [{ field: 'written', is: 'there', value: null }], sort: [{ field: 'written', down: true }], limit: 500 });
  const { records: answered } = useRecords(draft.answers ? inbox.ref : null, { kind: 'message', only: [{ field: 'mid', is: 'there', value: null }, { field: 'thread', is: 'equal', value: draft.thread ?? '' }], limit: 200 });
  const old = answered.find((one) => one.id === draft.answers);
  const tell = useSignals(inbox.ref, () => {});

  // Every change is kept, a moment after the last key. Nothing asks whether to.
  const keep = useCallback(async (): Promise<boolean> => {
    const fields = JSON.stringify(fieldsOf(now.current));
    if (fields === saved.current || (isEmpty(now.current) && saved.current === JSON.stringify(fieldsOf(start)))) return true;
    try {
      const away = !client.wire.online.get();
      if (away) waits.current?.();
      const it = save(client, now.current);
      waits.current = away ? it.undo : undefined;
      saved.current = fields;
      setState({ tone: 'quiet', text: (await orWaits(client, it.done)) === null ? 'Kept on this device' : 'Saved' });
      return true;
    } catch (e) {
      saved.current = '';
      setState({ tone: 'trouble', text: e instanceof Error ? e.message : 'Not saved' });
      return false;
    }
  }, [client, start]);
  useEffect(() => {
    if (JSON.stringify(fieldsOf(draft)) === saved.current) return;
    setState(undefined);
    const timer = setTimeout(() => void keep(), 700);
    return () => clearTimeout(timer);
  }, [draft, keep]);
  // Also when it is put away in the middle of a word.
  useEffect(() => () => { void keep(); }, [keep]);

  // Whoever shares the inbox sees that somebody is on it.
  useEffect(() => {
    if (!draft.thread) return;
    tell('replying', { thread: draft.thread });
    const timer = setInterval(() => tell('replying', { thread: draft.thread }), 6000);
    return () => clearInterval(timer);
  }, [tell, draft.thread]);

  const people = useMemo((): Reachable[] => known.map((one) => {
    const address = String(one.fields.email ?? '');
    const name = typeof one.fields.name === 'string' ? one.fields.name : address;
    return { id: one.id, name, address, face: { name, address } };
  }), [known]);
  const suggest = useCallback((typed: string) => people.filter((one) => `${one.name} ${one.address}`.toLowerCase().includes(typed.toLowerCase())), [people]);

  const add = (all: readonly File[]) => {
    for (const file of all) {
      const id = newId();
      setDraft((was) => ({ ...was, files: [...was.files, { id, name: file.name, bytes: file.size, progress: 0 }] }));
      client.do('upload', { label: 'attachments' }, { bytes: file, quiet: true }).done.then(
        (blob) => setDraft((was) => ({ ...was, files: was.files.map((one) => (one.id === id ? { id, name: file.name, bytes: file.size, blob: blob.id } : one)) })),
        () => { setDraft((was) => ({ ...was, files: was.files.filter((one) => one.id !== id) })); say(`${file.name} could not be added`); },
      );
    }
  };
  const drop = () => {
    saved.current = JSON.stringify(fieldsOf(now.current));
    const it = client.do('call', { ref: inbox.ref, action: 'drop_draft', on: draft.id, input: {} }, { waits: true, quiet: true });
    it.done.catch(() => {});
    onClose();
    say('Thrown away', it.undo);
  };
  const send = async (at?: number) => {
    setBusy(true);
    try {
      if (!(await keep())) return;
      const it = client.do('call', { ref: inbox.ref, action: 'send_draft', on: draft.id, input: at === undefined ? {} : { at } }, { waits: true, quiet: true });
      const answer = await orWaits(client, it.done);
      saved.current = JSON.stringify(fieldsOf(now.current));
      onClose();
      if (answer === null) {
        it.done.catch((e: Error) => { if (e instanceof Problem) say(`"${now.current.text.subject}" was not sent: ${e.message}`); });
        say('Goes out when you are back online', it.undo);
        return;
      }
      const goes = Number((answer.reply as { at?: number } | null)?.at ?? 0);
      say(at === undefined ? 'Sending' : `Goes out ${words.moment(goes)}`, it.undo);
    } catch (e) {
      setState({ tone: 'trouble', text: e instanceof Problem || e instanceof Error ? e.message : 'It was not sent' });
    } finally {
      setBusy(false);
    }
  };
  const more: Acts = [
    { id: 'write.later', label: 'Send later', icon: Clock, not: () => (draft.text.to.length === 0 ? 'Say who it goes to' : undefined), does: () => askWhen({ title: 'Send later', quick: soon(words, client.now()), onPick: (at) => void send(at) }) },
    '-',
    { id: 'write.drop', label: 'Throw away', icon: Trash2, does: drop },
  ];
  // An answer stays in the inbox where the conversation is.
  const senders = draft.answers ? all.filter((one) => one.inbox.ref === inbox.ref) : all;
  const here = senders.filter((one) => one.inbox.ref === inbox.ref);
  const sender = here.find((one) => one.address === draft.text.from) ?? here[0];
  const change = (text: LetterText) => {
    const to = senders.find((one) => one.id === text.from);
    // Nobody chose another one, so the inbox goes on choosing by itself.
    if (!to || to.id === sender?.id) return setDraft((was) => ({ ...was, text: { ...text, from: was.text.from } }));
    if (to.inbox.ref === inbox.ref) return setDraft((was) => ({ ...was, text: { ...text, from: to.address } }));
    // It is kept where it is sent from.
    if (saved.current) client.do('call', { ref: inbox.ref, action: 'drop_draft', on: draft.id, input: {} }, { waits: true, quiet: true }).done.catch(() => {});
    saved.current = '';
    setDraft((was) => ({ ...was, inbox: to.inbox, id: newId(), text: { ...text, from: to.address, text: signedBy(text.text, sender?.signature ?? '', to.signature) } }));
  };
  return (
    <Paper
      key={draft.id} value={{ ...draft.text, from: sender?.id }} onChange={change} as={as} onSize={onSize} onSend={() => void send()} onClose={onClose} answers={draft.answers !== undefined}
      senders={senders} suggest={suggest} files={draft.files} onFiles={add} onNoFile={(id) => setDraft((was) => ({ ...was, files: was.files.filter((one) => one.id !== id) }))}
      more={more} state={state} busy={busy}
      quoted={old && <Framed page={{ text: String(old.fields.start ?? ''), html: textPage(`${personOf(String(old.fields.name ?? '')).name}:\n${String(old.fields.start ?? '')}…`) }} label="What it answers" />}
    />
  );
}
