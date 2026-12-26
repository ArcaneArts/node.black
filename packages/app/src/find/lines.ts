// What the server found, the way the command bar and the page of a search show
// it, and where each of it opens.

import { type Answer, type Entry, type Hit as Found, partOf, TOP } from '@node-black/client';
import type { FoundLine, Hit, Lead, Marks } from '@node-black/ui';
import { MessageSquare } from 'lucide-react';
import { useMemo } from 'react';
import { toOther } from '../elsewhere.ts';
import { toRef } from '../route.ts';
import { useAddress, useKinds } from '../setup.tsx';

type Suggestion = Answer<'suggest'>[number];

/** A conversation, by the type its ref has. */
export const TALK = '_talk';

/** How far this clock is ahead of UTC, so that `on:today` is today here. */
export const ahead = (): number => -new Date().getTimezoneOffset();

/** `Sam` or `Mika Holm`, whoever it is from. */
export const whoOf = ({ by, from }: Pick<Found, 'by' | 'from'>): string => by?.name ?? (from ?? '').replace(/\s*<[^>]*>$/, '');

/** `projects / api`. Everything is in the organization, so that is only named
 * where there is nothing else to say. */
const names = (all: readonly { ref: string; name: string }[]) => (all.length > 1 && all[0]?.ref === TOP ? all.slice(1) : all).map((one) => one.name).join(' / ');

/** A message is called what it begins with. Beside its text that says the same
 * twice, so it is shown as what somebody said. */
export function saidBy(hit: Pick<Found, 'by' | 'from' | 'title' | 'title_marks' | 'text' | 'marks'>): { name: string; marks?: Marks; text: string; textMarks: Marks } {
  const who = whoOf(hit);
  const begins = who !== '' && hit.text.startsWith(hit.title.slice(0, 40).trimEnd());
  return begins ? { name: who, text: hit.text, textMarks: hit.marks } : { name: hit.title, marks: hit.title_marks, text: hit.text, textMarks: hit.marks };
}

/** The words to show again where a result opens, and about how far into the text
 * they are. */
export function wordsIn({ text, marks, at, page }: Pick<Found, 'text' | 'marks' | 'at' | 'page'>): string {
  const [first] = marks;
  if (!first || at === null) return '';
  // Words that follow each other are one place.
  let [from, to] = first;
  for (const [a, b] of marks) if (a >= to && /^[\s\p{P}]{1,3}$/u.test(text.slice(to, a))) to = b;
  return new URLSearchParams({ find: text.slice(from, to), ...(at + from > 0 && { near: String(at + from) }), ...(page && { page: String(page.number) }) }).toString();
}

/** Each place once. Two things that were said in the same conversation lead to
 * the same place, and the better one stands for both. */
export function once(hits: readonly Found[]): readonly Found[] {
  const seen = new Set<string>();
  return hits.filter(({ ref }) => !seen.has(ref) && seen.add(ref));
}

export interface Lines {
  suggested: (one: Suggestion) => Hit;
  /** For the command bar. */
  inside: (hit: Found) => Hit;
  /** For the page. */
  line: (hit: Found) => FoundLine & { hit: Found };
}

export function useLines(): Lines {
  const { leadOf, own, appOf } = useKinds();
  const address = useAddress();
  return useMemo(() => {
    /** Whether something is for another app than the one for one job that this is. */
    const isOther = (kind: string) => own !== undefined && !own.includes(kind);
    const open = (hit: Found): string => {
      const part = partOf(hit.ref);
      if (isOther(hit.entry.kind)) {
        const words = part.kind === 'record' && part.type === TALK ? '' : wordsIn(hit);
        return toOther(appOf(hit.entry.kind)?.id, `${toRef(hit.ref)}${words && `?${words}`}`);
      }
      // Only the conversation knows what it is about.
      if (part.kind === 'record' && part.type === TALK) return toRef(hit.ref);
      return address(hit.entry, { at: part, query: wordsIn(hit) });
    };
    const lead = (hit: Found): Lead => {
      const part = partOf(hit.ref);
      if (part.kind === 'path') return leadOf({ ...hit.entry, name: hit.title, kind: 'file', holds_nodes: false, bytes: null });
      if (part.kind !== 'record') return leadOf(hit.entry);
      if (hit.by) return { face: hit.by.id };
      const [, name = '', mail = ''] = /^(.*?)\s*<([^>]*)>$/.exec(hit.from ?? '') ?? ['', hit.from ?? '', hit.from ?? ''];
      return hit.from ? { face: { name: name || mail, address: mail } } : part.type === TALK ? { icon: MessageSquare } : leadOf(hit.entry);
    };
    /** Records are in their node, and a node is in its folder. */
    const where = ({ ref, entry }: Found) => {
      const part = partOf(ref);
      const folders = part.kind === 'path' ? part.path.split('/').slice(0, -1).map((name) => ({ ref, name })) : [];
      return names(part.kind === 'node' || (part.kind === 'record' && part.type === TALK) ? entry.above : [...entry.above, entry, ...folders]);
    };
    return {
      suggested: ({ ref, name, kind, user, above, marks, look, filled }) => ({
        id: ref, name, marks,
        // Only what its look needs. Everything else is asked for when it opens.
        ...(user ? { face: user.id, note: 'Avatar', to: toRef(ref) } : {
          ...leadOf({ ref, name, kind, above, level: 'read', holds_nodes: kind === 'folder', link: null, look, filled } as Partial<Entry> as Entry), note: names(above), to: isOther(kind) ? toOther(appOf(kind)?.id, toRef(ref)) : address({ ref: ref as Entry['ref'], name, kind, above }),
        }),
      }),
      inside: (hit) => {
        const isNode = partOf(hit.ref).kind === 'node';
        const shown = isNode ? { name: hit.title, marks: hit.title_marks, text: hit.text, textMarks: hit.marks } : saidBy(hit);
        const who = isNode || shown.name === whoOf(hit) ? '' : whoOf(hit);
        return { id: hit.ref, ...lead(hit), ...shown, text: hit.marks.length > 0 ? shown.text : undefined, note: [who, hit.page?.name, isNode ? names(hit.entry.above) : hit.entry.name].filter((one) => one && one !== hit.title).join(' · '), to: open(hit) };
      },
      line: (hit) => {
        const isNode = partOf(hit.ref).kind === 'node';
        const shown = isNode ? { name: hit.title, marks: hit.title_marks, text: hit.text, textMarks: hit.marks } : saidBy(hit);
        return {
          hit, id: hit.ref, ...lead(hit), ...shown, text: shown.text === shown.name ? undefined : shown.text,
          where: [shown.name !== whoOf(hit) && whoOf(hit), where(hit), hit.page?.name].filter(Boolean).join(' · '),
          at: hit.when ?? (isNode ? (hit.entry.changed ?? undefined) : undefined), to: open(hit),
        };
      },
    };
  }, [leadOf, address, own, appOf]);
}
