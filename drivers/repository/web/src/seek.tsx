// Searching in the files of one version: their names, and what is in them.

import { replace } from '@node-black/app';
import type { Entry } from '@node-black/client';
import { count, Find, Found, type FoundLine, Loading, type Marks, Nothing, Section, Text } from '@node-black/ui';
import { File } from 'lucide-react';
import { useEffect, useState } from 'react';
import { endOf, type Place, short, useLook } from './data.ts';
import { usePlaces } from './places.ts';

interface Lines { files: { path: string; lines: { line: number; text: string; at: number }[] }[]; more: boolean }
const MOST = 50;
/** After the last letter, before asking. */
const WAIT = 250;

export function Seek({ node, place }: { node: Entry; place: Place }) {
  const places = usePlaces(node);
  const [typed, setTyped] = useState(places.sought);
  const [text, setText] = useState(places.sought.trim());
  // The address follows every letter, so Back from a file finds it as it was.
  // Only the asking waits until somebody stops for a moment.
  const type = (words: string) => {
    setTyped(words);
    replace(`${places.to(place, 'search')}&q=${encodeURIComponent(words)}`);
  };
  useEffect(() => {
    const timer = setTimeout(() => setText(typed.trim()), WAIT);
    return () => clearTimeout(timer);
  }, [typed]);
  const { data: names } = useLook<{ files: string[] }>(node.ref, 'find_files', text ? { at: place.name, words: text, limit: 8 } : null);
  const { data: lines, error } = useLook<Lines>(node.ref, 'search', text ? { at: place.name, text, limit: MOST, ...(place.path && { inside: [place.path] }) } : null);
  const to = (path: string, line?: number) => places.to({ name: place.name, path }, 'files', line);
  const found = (lines?.files ?? []).flatMap(({ path, lines }) => lines.map((one): FoundLine => ({
    id: `${path}:${one.line}`, name: endOf(path), icon: File, where: `${path}, line ${one.line}`, to: to(path, one.line), ...shown(one, text.length),
  })));
  const named = (names?.files ?? []).map((path): FoundLine => ({ id: path, name: endOf(path), icon: File, where: path, to: to(path) }));
  const version = place.fixed ? `commit ${short(place.name)}` : place.name;
  return (
    <>
      <Find label={place.path ? `Search in ${place.path}` : 'Search in all files'} value={typed} onFind={type} focus>
        {text && lines ? `${count(found.length, 'line')}${lines.more ? ' and more' : ''} on ${version}` : undefined}
      </Find>
      {!text ? <Text quiet>{`Names of files, and every line on ${version}.`}</Text>
        : error ? <Nothing title="That cannot be searched for">{error.message}</Nothing>
        : !names || !lines ? <Loading />
        : named.length === 0 && found.length === 0 ? <Nothing title={`Nothing on ${version} has “${text}” in it`} />
        : (
          <>
            {named.length > 0 && <Section title="Files"><Found label="Files" lines={named} /></Section>}
            {found.length > 0 && <Section title="Lines"><Found label="Lines" lines={found} /></Section>}
            {lines.more && <Text quiet>There is more. Another word narrows it.</Text>}
          </>
        )}
    </>
  );
}

/** A line without the space it begins with, and where the words are in it. */
export function shown({ text, at }: { text: string; at: number }, length: number): { text: string; textMarks: Marks } {
  const line = text.trimStart();
  const from = Math.max(0, at - (text.length - line.length));
  return { text: line.trimEnd(), textMarks: [[from, from + length]] };
}
