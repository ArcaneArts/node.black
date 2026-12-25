// One entry: what is seen, and what is hidden until somebody asks for it.

import { Act, ActRow, type Acts, type Cover, Covered, Facts, Heading, Loading, Nothing, say, Section, show, Text, usePerson, useWords } from '@node-black/ui';
import { ExternalLink, History, Pencil, Trash2 } from 'lucide-react';
import { useEffect, useMemo, useState } from 'react';
import { about, linkOf, NAMES, type Seen } from './entries.ts';
import { askEntry, InVault } from './forms.tsx';
import { type Code, type Earlier, type Item, type Session, whyNot } from './session.ts';

/** One line of an entry. */
interface Line extends Cover {
  link?: string | undefined;
}

/** The lines of an entry. `past` is an earlier version. */
function linesOf(session: Session, item: string, seen: Seen, past: string | undefined, code: { now: Code | null; set: (code: Code | null) => void }): Line[] {
  const hidden = (id: string, name: string): Line => ({ id, name, get: (why) => session.reveal(item, id, why, past) });
  const has = new Set(seen.has);
  const { now } = code;
  return [
    ...(seen.user ? [{ id: 'user', name: 'User name', value: seen.user }] : []),
    ...(has.has('password') ? [hidden('password', 'Password')] : []),
    ...(has.has('totp') ? [now
      ? { id: 'code', name: 'Code', value: now.digits, until: now.until, every: now.every }
      : past ? hidden('totp', 'Secret of the code')
      : { id: 'code', name: 'Code', get: async (why) => { const got = await session.code(item, why); if (got && why === 'shown') code.set(got); return got && got.digits; } } satisfies Line] : []),
    ...(has.has('value') ? [hidden('value', 'Value')] : []),
    ...(seen.addresses ?? []).map((one, i): Line => ({ id: `address.${i}`, name: i === 0 ? 'Address' : `Address ${i + 1}`, value: one, link: linkOf(one) })),
    ...(seen.fields ?? []).map((one, i): Line => (one.hidden ? hidden(`fields/${i}`, one.name) : { id: `fields/${i}`, name: one.name, value: one.value ?? '' })),
    ...(has.has('notes') ? [hidden('notes', seen.sort === 'note' ? 'Note' : 'Notes')] : []),
    ...(has.has('passkey') ? [...(seen.site ? [{ id: 'site', name: 'Passkey for', value: seen.site }] : []), hidden('passkey', 'All of the passkey')] : []),
  ];
}

const acts: Acts<Line> = [{ id: 'line.open', label: 'Open it', icon: ExternalLink, fits: (one) => one.link !== undefined, does: (one) => { window.open(one.link, '_blank', 'noopener,noreferrer'); } }];

/** The code goes on by itself for as long as somebody looks at it. */
function useCode(session: Session, item: string): { now: Code | null; set: (code: Code | null) => void } {
  const [now, set] = useState<Code | null>(null);
  useEffect(() => set(null), [item]);
  useEffect(() => {
    if (!now) return;
    const hide = () => { if (document.visibilityState === 'hidden') set(null); };
    document.addEventListener('visibilitychange', hide);
    const timer = setTimeout(() => { session.code(item, 'shown').then(set, () => set(null)); }, Math.max(200, now.until - Date.now() + 50));
    return () => { clearTimeout(timer); document.removeEventListener('visibilitychange', hide); };
  }, [now, session, item]);
  return useMemo(() => ({ now, set }), [now]);
}

export function EntryPage({ session, item, not, sections, onRemove }: { session: Session; item: Item; not: string | undefined; sections: readonly string[]; onRemove: (items: readonly Item[]) => void }) {
  const code = useCode(session, item.id);
  const { ago } = useWords();
  const by = usePerson(item.by ?? '');
  const { seen } = item;
  const change = () => { session.whole(item.id).then((entry) => { if (entry) askEntry(session, seen.sort, sections, { item, entry }); }, (e: unknown) => say(whyNot(e))); };
  return (
    <>
      <Heading name={seen.title}>{[NAMES[seen.sort].one, about(seen)].filter(Boolean).join(', ')}</Heading>
      <Covered label={seen.title} rows={linesOf(session, item.id, seen, undefined, code)} acts={acts} />
      {seen.has.includes('passkey') && <Text quiet>It is kept here, and can be taken to another program. No browser or phone signs in with it from here yet.</Text>}
      <ActRow>
        <Act do={{ label: 'Change', icon: Pencil, not: () => not, does: change }} />
        {item.earlier > 0 && <Act do={{ label: item.earlier === 1 ? '1 earlier version' : `${item.earlier} earlier versions`, icon: History, does: () => askEarlier(session, item, not) }} />}
        <Act do={{ label: 'Remove', icon: Trash2, not: () => not, does: () => onRemove([item]) }} />
      </ActRow>
      <Facts facts={[{ name: 'Changed', value: `${ago(item.changed)}${item.by ? ` by ${by.name}` : ''}` }, ...(item.made !== item.changed ? [{ name: 'Added', value: ago(item.made) }] : [])]} />
    </>
  );
}

const askEarlier = (session: Session, item: Item, not: string | undefined): void => {
  show((close) => (
    <InVault session={session} title={`${item.seen.title}, earlier`} onClose={close}>
      {() => <EarlierVersions session={session} item={item} not={not} onDone={close} />}
    </InVault>
  ));
};

function EarlierVersions({ session, item, not, onDone }: { session: Session; item: Item; not: string | undefined; onDone: () => void }) {
  const [all, setAll] = useState<Earlier[] | null>();
  const [why, setWhy] = useState('');
  const { moment } = useWords();
  useEffect(() => { session.earlier(item.id).then(setAll, (e: unknown) => setWhy(whyNot(e))); }, [session, item.id]);
  const bring = (was: Earlier) => {
    void (async () => {
      const [now, old] = [await session.whole(item.id), await session.whole(item.id, was)];
      if (!now || !old || !(await session.change(item, now, old))) return;
      onDone();
      say(`${old.title} is what it was`);
    })().catch((e: unknown) => say(whyNot(e)));
  };
  if (why) return <Nothing title="They cannot be shown">{why}</Nothing>;
  if (!all) return <Loading as="side" />;
  return all.map((one) => (
    <Section key={one.id} title={moment(one.changed)} act={<Act plain do={{ label: 'Bring back', not: () => not, does: () => bring(one) }} />}>
      <Covered label={`As it was on ${moment(one.changed)}`} rows={linesOf(session, item.id, one.seen, one.id, { now: null, set: () => {} })} />
    </Section>
  ));
}
