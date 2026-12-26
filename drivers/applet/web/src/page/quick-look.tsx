// What a small app is, before it runs: who wrote it and which places it wants to use.
// It only ever runs on its page, where somebody agreed to that.

import { type KindQuick, useKinds, useMe, useVersions } from '@node-black/app';
import { useAsk, useAskAll, useList } from '@node-black/client';
import { Headline, List, Loading, Nothing, QuickPage, Section, Strong, Text, useWords } from '@node-black/ui';
import { useMemo } from 'react';
import { type App, readApp } from '../kit/read.ts';
import { mayDo } from './screen.tsx';
import { placeOf } from './places.ts';

export default function AppQuick({ node }: KindQuick) {
  const { data, error } = useAsk('read', { ref: node.ref });
  const me = useMe();
  const { leadOf } = useKinds();
  const { moment } = useWords();
  const { items: users } = useList('avatars', { limit: 1000 });
  const { versions } = useVersions(node);
  const text = data?.text;
  const app = useMemo((): App | string | null => {
    if (typeof text !== 'string' || text.trim() === '') return null;
    try { return readApp(text); } catch (e) { return (e as Error).message; }
  }, [text]);
  const uses = typeof app === 'object' && app ? app.uses : [];
  const entries = useAskAll('get', uses.map((one) => ({ ref: one.at })));
  if (error) return <QuickPage><Nothing title="This app cannot be read">{error.message}</Nothing></QuickPage>;
  if (!data) return <QuickPage><Loading as="page" /></QuickPage>;
  if (app === null) return <QuickPage><Nothing title="There is nothing in this app yet" /></QuickPage>;
  if (typeof app === 'string') return <QuickPage><Nothing title="This app has a mistake in it">{app}</Nothing></QuickPage>;
  const last = versions.at(-1);
  const known = { me: me?.user.id ?? '', users: new Set(users.map((one) => one.id)), top: me?.top.ref, avatars: me?.users };
  const found = uses.map((use, i) => placeOf(use, entries[i]?.data, known));
  return (
    <QuickPage room="reading">
      <Headline><Strong>{node.name.replace(/\.applet$/i, '')}</Strong> {uses.length === 0 ? 'uses nothing of yours.' : `works with ${uses.length === 1 ? 'one place' : `${uses.length} places`}.`}</Headline>
      {found.length > 0 && <Section><List label="What it uses" rows={found.map(({ use, entry, place, not }) => ({ id: use.name, name: entry && place ? entry.name : 'Something you cannot use here', ...(entry && place && leadOf(entry)), dim: !place, note: [place && mayDo(place, use.may), not].filter(Boolean).join('. ') }))} /></Section>}
      <Section><Text quiet>It runs once you open it.{last ? ` Last changed by ${users.find((one) => one.id === last.who)?.name ?? 'somebody'}, ${moment(last.at)}.` : ''}</Text></Section>
    </QuickPage>
  );
}
