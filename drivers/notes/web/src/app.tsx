// The Notes app: every note somebody can open in one calm list, the latest
// first, and the page of one beside it. On a phone it is one or the other.

import { type AppScreen, replace, toApp, useEverywhere, useCustomizeMany, useNodeActs, useOfflineStrip, useRoute, withQuery } from '@node-black/app';
import { type Entry, nodeOf, useClient, useGoing, useList, useNode } from '@node-black/client';
import { Act, ActRow, type Action, type Acts, acts, Browse, Compose, count, Dialog, Find, Loading, Nothing, NotHere, say, show as open, Split, Tabs, type Thing, useOffer, useWidth, useWords } from '@node-black/ui';
import { CalendarDays, Feather, Globe, NotebookPen, SquarePen, Trash2 } from 'lucide-react';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { among, dayOfNote, dayTitle, groupOf, isTemplate, monthOf, type Note, noteOf, startOf } from './about.ts';
import { fromTemplate, newNote, show, today, writeDown } from './make.ts';
import { useNotes } from './notes.ts';
import { NotePage } from './page.tsx';

type Side = 'notes' | 'journal' | 'templates';

/** The actions of a node, for a note that has more to it. */
const forNote = (all: Acts<Entry>): Acts<Note> => all.map((one) => (one === '-' ? one : {
  ...one,
  label: typeof one.label === 'string' ? one.label : (it: Note) => (one.label as (on: Entry) => string)(it.entry),
  command: typeof one.command === 'function' ? (it: Note) => (one.command as (on: Entry) => string)(it.entry) : one.command,
  fits: one.fits && ((it: Note) => one.fits?.(it.entry) ?? true),
  not: one.not && ((it: Note) => one.not?.(it.entry)),
  on: one.on && ((it: Note) => one.on?.(it.entry) ?? false),
  more: one.more && ((it: Note) => one.more?.(it.entry) ?? { acts: [] }),
  does: (it: Note) => one.does(it.entry),
}));

export default function NotesApp({ at, open: came }: AppScreen) {
  const client = useClient();
  const words = useWords();
  const phone = useWidth() === 'phone';
  const { online } = useGoing();
  const offline = useOfflineStrip();
  const { query } = useRoute();
  const { notes, loading, error } = useNotes();
  const [side, setSide] = useState<Side>('notes');
  const [text, setText] = useState('');
  const [on, setOn] = useState<Record<string, string>>({});
  const now = words.date(client.now());

  const it = useMemo(() => ({ client, words, notes }), [client, words, notes]);
  const folder = on.in;
  const all = useMemo(() => {
    const quiet = (does: Promise<void>) => void does.catch((e: unknown) => say(e instanceof Error ? e.message : 'That did not work'));
    return acts()('notes', {
      write: {
        label: 'Write something down', icon: Feather, keys: 'Shift+N',
        does: () => open((close) => (
          <Dialog title="Write something down" onClose={close}>
            <Compose label="It goes on today's page" onSend={(said) => { close(); quiet(writeDown(it, said)); }} />
          </Dialog>
        )),
      },
      today: { label: 'Today', icon: CalendarDays, keys: 'T', does: () => { setSide('journal'); quiet(today(it)); } },
      make: { label: 'New note', icon: SquarePen, keys: 'N', does: () => { setSide('notes'); setText(''); quiet(newNote(it, folder)); } },
    });
  }, [it, folder]);

  // Kept on this device, so that a new note finds its folder without a
  // connection too.
  useList('list', { ref: `node:${client.me}` });

  // The list has a bar of its own, so its keys work on every note too.
  useOffer<void>([all.make, all.today, all.write], undefined, 'Notes');

  // `?new` is what a phone offers when somebody holds the icon of the app. With a
  // note in the address, it says that this one is new.
  const begins = query.has('new') && !at && !came;
  useEffect(() => {
    if (!begins) return;
    replace(withQuery(query, { new: null }));
    all.make.does(undefined);
  }, [begins]);

  // The one that is open. In the address, so that Back and links work.
  const ref = at ? `node:${at.split('/')[0]}` : came;
  const { data: node, error: missing } = useNode(ref ?? null);
  const gone = node !== undefined && node.trashed !== null;
  // With room beside the list, the latest one is there from the start.
  const latest = notes.find((one) => !isTemplate(one) && dayOfNote(one) === null)?.id;
  useEffect(() => {
    if (gone || (!ref && !phone && latest && !begins)) replace(toApp('notes', !phone && latest && latest !== ref ? nodeOf(latest) : ''));
  }, [ref, phone, latest, gone]);

  const searching = text.trim() !== '';
  const found = useList('search', searching ? { text, kind: 'note', limit: 100, ahead: -new Date().getTimezoneOffset() } : null);
  const shown = useMemo(() => {
    const known = new Map(notes.map((one) => [one.id, one]));
    const here = (one: Note) => !folder || one.entry.above.some((each) => each.ref === folder);
    if (searching) {
      // Without a connection it looks through what is on this device.
      const seen = new Set<string>();
      const hits = online && !found.error ? found.items.flatMap((hit): Note[] => {
        // A comment on a note is found by itself, and leads to the same note.
        const { ref } = hit.entry;
        if (seen.has(ref)) return [];
        seen.add(ref);
        const one = known.get(ref) ?? noteOf(hit.entry);
        return [{ ...one, start: startOf(hit.text, one.title) }];
      }) : among(notes, text);
      return hits.filter(here);
    }
    if (side === 'templates') return notes.filter((one) => isTemplate(one) && here(one));
    if (side === 'journal') return notes.filter((one) => dayOfNote(one) !== null && here(one)).sort((a, b) => b.title.localeCompare(a.title));
    return notes.filter((one) => !isTemplate(one) && dayOfNote(one) === null && here(one));
  }, [notes, searching, text, found.items, found.error, online, side, folder]);

  const folders = useMemo(() => {
    const names = new Map<string, string>();
    for (const one of notes) if (one.folder) names.set(one.folder.ref, one.folder.name);
    return [...names].map(([id, name]) => ({ id, name })).sort((a, b) => a.name.localeCompare(b.name));
  }, [notes]);

  const shared = useNodeActs();
  const rows = useMemo((): Acts<Note> => {
    const use: Action<Note> = { id: 'note.use', label: 'New note from this', icon: SquarePen, fits: isTemplate, does: (one) => void fromTemplate(it, one, folder).catch(() => {}) };
    return [use, ...forNote(shared.filter((one) => one === '-' || one.id !== 'node.open'))];
  }, [shared, it, folder]);
  const look = useCustomizeMany();
  const many = useMemo((): Acts<readonly Note[]> => [{
    ...look, label: 'Customize', command: undefined, not: undefined, on: undefined, fits: (some) => look.fits?.(some.map((one) => one.entry)) ?? true,
    more: (some) => look.more?.(some.map((one) => one.entry)) ?? { acts: [] }, does: (some) => look.does(some.map((one) => one.entry)),
  }, '-', {
    id: 'note.trash', label: 'Move to trash', icon: Trash2, keys: 'Backspace',
    not: (some) => (some.some((each) => each.entry.level === 'read') ? 'Some need Write' : undefined),
    does: (some) => {
      const sent = some.map((each) => client.do('trash', { ref: each.id }));
      say(`${count(some.length, 'note')} moved to the trash`, () => { for (const one of sent) one.undo(); });
    },
  }], [client, look]);

  const draw = useCallback((one: Note): Thing => {
    const day = dayOfNote(one);
    // A page of a journal is called after its day, the way people say it.
    const name = day ? dayTitle(day) : one.title;
    return { id: one.id, name, start: day ? startOf(one.start, name) : one.start, note: [words.ago(one.at), one.folder?.name].filter(Boolean).join(', ') };
  }, [words]);
  const group = (one: Note) => (side === 'journal' && !searching ? monthOf(dayOfNote(one) ?? now, now) : groupOf(words.date(one.at), now));

  const hasTemplates = notes.some(isTemplate);
  // In an app of its own there is no other search than this one.
  const lookIn = useEverywhere();
  const everywhere = lookIn && searching ? { label: 'Look everywhere', icon: Globe, does: () => lookIn(text) } : null;
  const entry = node ?? notes.find((one) => one.id === ref)?.entry;
  const list = (
    <>
      {(phone || !entry) && offline}
      <Find
        label="Search notes" value={text} onFind={setText} on={on} onFilter={setOn}
        filters={folders.length > 1 ? [{ id: 'in', name: 'Folder', options: folders }] : []}
      />
      {!searching && (
        <Tabs<Side>
          label="Which notes" at={side} onGo={setSide}
          tabs={[{ id: 'notes', name: 'Notes' }, { id: 'journal', name: 'Journal' }, ...(hasTemplates ? [{ id: 'templates' as const, name: 'Templates' }] : [])]}
        />
      )}
      {(searching ? found.loading && online : loading) && shown.length === 0 ? <Loading />
        : error && notes.length === 0 ? <NotHere name="Notes" />
        : shown.length === 0 ? (
          searching ? <Nothing title="Nothing found" {...(everywhere && { act: everywhere })}>Try fewer words, or tag:boats for a tag.</Nothing>
          : side === 'journal' ? <Nothing title="No pages yet" icon={CalendarDays} act={all.today}>One page for each day, for whatever happens.</Nothing>
          : <Nothing title="No notes yet" icon={NotebookPen} act={all.make}>Every Markdown file you can open shows up here, wherever it is.</Nothing>
        ) : (
          <Browse<Note>
            label="Notes" lines={3} things={shown} draw={draw} {...(!searching && { group })} acts={rows} many={many} swipe={{ left: 'node.trash' }}
            chosen={ref ?? null} {...(!phone && { onChoose: (one: Note) => replace(toApp('notes', nodeOf(one.id))) })} onOpen={(one) => show(one.id)}
          />
        )}
      {everywhere && shown.length > 0 && <ActRow><Act do={everywhere} /></ActRow>}
    </>
  );
  return (
    <Split label="Notes" title="Notes" tools={<><Act quiet do={all.write} /><Act quiet do={all.today} /></>} main={<Act quiet do={all.make} />} list={list}>
      {!ref || gone ? null
        : entry ? <NotePage key={ref} node={entry} back={{ to: toApp('notes'), name: 'Notes' }} fresh={query.has('new')} />
        : missing ? <NotHere name="This note" />
        : <Loading />}
    </Split>
  );
}
