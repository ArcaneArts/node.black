// A file with settings: its values, or its code. Both are the same text, with one
// undo, and others can be in it. Which of the two somebody used last is kept for
// each format, with their account.

import { type Drawing, TextPage, type TextPageProps } from '@node-black/app';
import { useChoice } from '@node-black/client';
import type { Editor } from '@node-black/editor';
import { type Format, formatOf, loadSettings, type Settings as Reader } from '@node-black/settings';
import { Act, type Acts, acts, copyText, Find, Loading, Nothing, say, type Setting, Settings, Strip } from '@node-black/ui';
import { ChevronsDownUp, ChevronsUpDown, CodeXml, Copy, Redo2, SlidersHorizontal, Undo2 } from 'lucide-react';
import { createContext, useCallback, useContext, useEffect, useMemo, useState, useSyncExternalStore } from 'react';
import { SettingsFile } from './file.ts';
import { meant, openTo, rowsOf } from './rows.ts';

/** Why the code is there although somebody likes the values more. */
type Instead = 'broken' | 'large' | 'gone' | 'line';

interface Given {
  reader: Reader | null;
  /** The text that is open, as values. */
  file: SettingsFile | null;
  format: Format;
  onCode: (line: number) => void;
}
const Now = createContext<Given | null>(null);

const nothing = () => () => {};
const zero = () => 0;
/** Draws again whenever the file was read again. */
const useFile = (file: SettingsFile | null): number => useSyncExternalStore(file?.subscribe ?? nothing, file ? () => file.version : zero);

/** One preference for both, because it is one format. */
const NAMES: Readonly<Partial<Record<Format, string>>> = { json5: 'json' };

export default function SettingsPage(page: TextPageProps) {
  const format = formatOf(page.node.name) ?? 'json';
  const { value: view, known, choose } = useChoice(`open/${NAMES[format] ?? format}`, (value) => (value === 'code' ? 'code' : 'form'));
  const [reader, setReader] = useState<Reader | null>(null);
  const [editor, setEditor] = useState<Editor | null>(null);
  /** Not said yet: then it depends on how the file was when it was opened. Later
   * somebody may be in the middle of a word. */
  const [said, setInstead] = useState<Instead | null>();
  useEffect(() => {
    let here = true;
    loadSettings().then((it) => here && setReader(it), () => here && setInstead('gone'));
    return () => { here = false; };
  }, []);
  const file = useMemo(() => (reader && editor ? new SettingsFile(reader, format, editor) : null), [reader, editor, format]);
  useEffect(() => file?.start(), [file]);
  useFile(file);
  const wrong = file?.wrong ?? null;
  const first = useMemo(() => file?.wrong?.how ?? null, [file]);
  const instead = said === undefined ? first : said;
  const line = wrong?.how === 'broken' ? wrong.broken.line : null;
  const why = wrong?.how === 'broken' ? wrong.broken.why : '';
  useEffect(() => {
    if (!editor) return;
    // Not while somebody types the rest of it.
    const timer = setTimeout(() => { editor.problems = line === null ? [] : [{ line, text: `This cannot be read: ${why}`, how: 'wrong' }]; }, line === null ? 0 : 700);
    return () => clearTimeout(timer);
  }, [editor, line, why]);

  const goTo = useCallback((to: number) => { requestAnimationFrame(() => editor?.goTo(to)); }, [editor]);
  const onCode = useCallback((to: number) => {
    setInstead('line');
    goTo(to);
  }, [goTo]);
  const given = useMemo(() => ({ reader, file, format, onCode }), [reader, file, format, onCode]);
  const form = known && view === 'form' && instead === null;
  const toForm = () => {
    setInstead(null);
    choose('form');
  };
  const turn = form
    ? <Act quiet do={{ label: 'Show the code', icon: CodeXml, does: () => choose('code') }} />
    : <Act quiet do={{ label: 'Show the values', icon: SlidersHorizontal, not: () => (line !== null ? `Line ${line} cannot be read` : wrong?.how === 'large' ? 'There are too many' : instead === 'gone' ? 'Needs a connection' : undefined), does: toForm }} />;
  const strip = (
    form && line !== null ? <Strip>Somebody is changing the code, and line {line} cannot be read right now.</Strip>
      : form ? undefined
      : instead === 'broken' && line !== null ? <Strip tone="trouble" act={{ label: 'Go there', does: () => goTo(line) }}>Line {line} cannot be read: {why}.</Strip>
      : instead === 'broken' && view === 'form' ? <Strip tone="quiet" act={{ label: 'Show the values', does: toForm }}>It can be read again.</Strip>
      : instead === 'large' && wrong?.how === 'large' ? <Strip tone="quiet">There are {wrong.many.toLocaleString('en')} values in it, so this is the code.</Strip>
      : undefined
  );
  if (!known) return <Loading as="page" />;
  return (
    <Now.Provider value={given}>
      <TextPage {...page} {...(strip && { strip })} tools={<>{page.tools}{turn}</>} onReady={setEditor} drawn={form ? Form : undefined} />
    </Now.Provider>
  );
}

/** What can be done to a line besides changing it. */
const menuOf = (toCode: (row: Setting) => void): Acts<Setting> => {
  const all = acts<Setting>()('setting', {
    code: { label: 'Show in the code', icon: CodeXml, fits: ({ holds }) => holds !== 'add', does: toCode },
    copy: { label: 'Copy the name', icon: Copy, fits: ({ holds, name }) => holds !== 'add' && typeof name === 'string', does: ({ name }) => { void copyText(String(name)).then(() => say('Copied the name')); } },
  });
  return [all.code, all.copy];
};

/** The values, in place of the letters. */
function Form({ text, editor, can }: Drawing) {
  const given = useContext(Now);
  const reader = given?.reader ?? null;
  const old = useMemo(() => (editor === null && !can && reader && given ? new SettingsFile(reader, given.format, text) : null), [reader, editor, can, text, given?.format]);
  // Never the values of the newest text for an older one.
  const file = editor ? (given?.file ?? null) : old;
  const version = useFile(file);
  const undos = useSyncExternalStore(editor?.watch ?? nothing, () => (editor ? `${editor.now().undo} ${editor.now().redo} ${editor.now().locked}` : ''));
  const [find, setFind] = useState('');
  const [turned, setTurned] = useState<ReadonlyMap<string, boolean>>(new Map());
  const [to, setTo] = useState<number | null>(null);
  const first = useMemo(() => (file && file.values.length > 0 ? openTo(file.values) : 1), [file]);
  const depth = to ?? first;
  const may = can && file !== null && file.wrong === null && !undos.endsWith('true');
  const { rows, found } = useMemo(() => (file ? rowsOf({ values: file.values, ids: file.ids, isOpen: (id, level) => turned.get(id) ?? level < depth, find, can: may }) : { rows: [], found: 0 }), [file, version, turned, depth, find, may]);

  const of = (id: string) => file?.values[file.ids.indexOf(id)];
  const toCode = useCallback((row: Setting) => { if (file) given?.onCode(file.lineOf(row.id)); }, [file, given?.onCode]);
  const menu = useMemo(() => menuOf(toCode), [toCode]);
  if (!file) return <Loading />;
  const [canUndo, canRedo] = undos.split(' ');
  const undo = () => { if (canUndo === 'true') editor?.do('undo'); };
  const redo = () => { if (canRedo === 'true') editor?.do('redo'); };
  const isOpen = rows.some((row) => row.holds === 'section' && row.on);
  if (file.wrong && file.values.length === 0) return <Nothing title="This version can only be read as code">{file.wrong.how === 'broken' ? `Line ${file.wrong.broken.line} cannot be read.` : 'It has too many values.'}</Nothing>;
  return (
    <Settings
      label="Settings" rows={rows} locked={!may} onUndo={undo} onRedo={redo} onCode={toCode} {...(editor && { acts: menu })}
      onFold={(row, open) => setTurned((was) => new Map(was).set(row.id, open))}
      onSet={(row, now) => {
        const one = of(row.id);
        return one ? file.set(row.id, meant(one, now)) : 'Somebody took this out.';
      }}
      onAdd={(row, words) => {
        const list = row.id.slice(0, -2);
        return file.add(list, row.value === 'text' ? { kind: 'text', text: words } : row.value === 'number' || row.value === 'date' ? { kind: 'written', text: words } : { kind: 'typed', text: words });
      }}
      onTake={(row) => file.take(row.id)}
      none={find ? <Nothing title="Nothing found">No name and no value has “{find}” in it.</Nothing> : <Nothing title="Nothing in it yet" {...(may && { act: { label: 'Show the code', icon: CodeXml, does: () => given?.onCode(1) } })}>The first setting is written in the code.</Nothing>}
      bar={(
        <>
          <Find label="Find a setting" value={find} onFind={setFind}>{find && `${found.toLocaleString('en')} found`}</Find>
          {may && <Act quiet do={{ label: 'Undo', icon: Undo2, not: () => (canUndo === 'true' ? undefined : 'Nothing to undo'), does: undo }} />}
          {may && <Act quiet do={{ label: 'Redo', icon: Redo2, not: () => (canRedo === 'true' ? undefined : 'Nothing to redo'), does: redo }} />}
          {!find && rows.some((row) => row.holds === 'section') && <Act quiet do={isOpen ? { label: 'Fold everything', icon: ChevronsDownUp, does: () => { setTurned(new Map()); setTo(0); } } : { label: 'Open everything', icon: ChevronsUpDown, does: () => { setTurned(new Map()); setTo(Infinity); } }} />}
        </>
      )}
    />
  );
}
