// The page of a note, in the app beside the list and in the tree by itself.

import { TextPage, titleOf, useKinds, useLinks, useWay } from '@node-black/app';
import { type Entry, useClient, useList } from '@node-black/client';
import { type Acts, acts, List, Section, useWords } from '@node-black/ui';
import { FileDown, LayoutTemplate, Printer } from 'lucide-react';
import { useMemo } from 'react';
import { print, saveAsPage } from './export.ts';
import { dayOfNote, dayTitle, noteOf } from './about.ts';
import { asTemplate } from './make.ts';
import { useNaming } from './naming.ts';

/** What leads here, from other notes and from anywhere else. */
function Linked({ node }: { node: Entry }) {
  const { items } = useList('backlinks', { ref: node.ref, limit: 100 });
  // One line for each place, however often it leads here, the latest first. What
  // is in the trash is only there for whoever may put it back.
  const from = useMemo(() => {
    const places = new Map(items.filter(({ entry }) => !entry.trashed).map((one) => [one.entry.ref, one]));
    return [...places.values()].sort((a, b) => (b.entry.changed ?? 0) - (a.entry.changed ?? 0));
  }, [items]);
  const { leadOf } = useKinds();
  const { ago } = useWords();
  const way = useWay();
  if (from.length === 0) return null;
  return (
    <Section title="Linked from" quiet>
      <List label="Linked from" rows={from.map(({ ref, entry }) => ({ id: ref, name: titleOf(entry.name), note: [entry.above.at(-1)?.name, entry.changed && ago(entry.changed)].filter(Boolean).join(', '), to: way(ref, entry.kind), ...leadOf(entry) }))} />
    </Section>
  );
}

export function NotePage({ node, back, fresh = false, onText }: {
  node: Entry;
  /** To the list, where it stands beside or before this. */
  back?: { to: string; name: string };
  /** It was just made, so somebody wants to write. */
  fresh?: boolean;
  onText?: (text: string, typed: boolean) => void;
}) {
  const client = useClient();
  const words = useWords();
  const links = useLinks();
  const name = useNaming(node);
  // A page of the journal is called what it is called in the list.
  const day = dayOfNote(noteOf(node));
  const title = day ? dayTitle(day) : titleOf(node.name);
  const own: Acts<Entry> = useMemo(() => {
    const all = acts<Entry>()('note', {
      print: { label: 'Print, or save as PDF', icon: Printer, keys: 'Mod+P', does: (on) => void print(client, links, on, title) },
      page: { label: 'Save as a web page', icon: FileDown, does: (on) => void saveAsPage(client, links, on, title) },
      template: { label: 'Make it a template', icon: LayoutTemplate, does: (on) => void asTemplate({ client, words, notes: [] }, on, title) },
    });
    return [all.print, all.page, all.template];
  }, [client, links, words, title]);
  return (
    <TextPage
      node={node} what="page" called="Note" acts={own} beside={<Linked node={node} />} focus={fresh} {...(back && { back, title })}
      onText={(text, typed) => { name(text, typed); onText?.(text, typed); }}
    />
  );
}
