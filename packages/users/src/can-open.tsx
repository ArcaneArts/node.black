// What an avatar can open, as a list that anybody can read: the place, what may be
// done there, and where that comes from. A folder unfolds into what is in it.

import { go, useAddress, useKinds, useRoute, withQuery } from '@node-black/app';
import { type Connection, type Entry, type Level, nodeOf, refOf, type Share, useAskAll, useInside, useList } from '@node-black/client';
import { type Acts, acts, List, listed, Loading, type Row, Section, Text, useWords } from '@node-black/ui';
import { ArrowRight, Folder, UserRoundPlus } from 'lucide-react';
import { useMemo } from 'react';
import type { AccountPage } from './account.ts';
import { atMost, type Standing, standsAt, standsIn } from './levels.ts';
import { called, flat, hasIn, keptOut } from './reach.ts';

const WORD: Record<Level, string> = { read: 'Read', write: 'Write', admin: 'Admin' };

type Place = Row & { entry: Entry; stands: Standing };
interface Whose {
  /** In a sentence: `you`, `Claude`. */
  who: string;
  /** Everything the avatar was given, by ref. */
  given: ReadonlyMap<string, Share>;
  /** The script this is about, if it is not the avatar itself. */
  through: Connection | undefined;
}

/** What can be done to a row. The list says how it is, and this is where to change
 * it. */
function usePlaceActs(): Acts<Place> {
  const address = useAddress();
  const { query } = useRoute();
  return useMemo(() => {
    const all = acts<Place>()('open', {
      open: { label: 'Open', icon: ArrowRight, fits: ({ entry }) => entry.level !== null, does: ({ entry }) => go(address(entry)) },
      share: { label: 'Who can open it', icon: UserRoundPlus, fits: ({ entry }) => entry.level !== null, does: ({ entry }) => go(withQuery(query, { share: entry.ref })) },
    });
    return [all.open, all.share];
  }, [address, query]);
}

function useRow({ who, through }: Whose) {
  const { leadOf } = useKinds();
  const { day } = useWords();
  const address = useAddress();
  return (entry: Entry, stands: Standing, { name = entry.name, note }: { name?: string; note?: string } = {}): Place => {
    const level = atMost(stands.level, through?.limits);
    const why = level === null ? (entry.limited ? 'It has a list of people of its own' : 'Not shared with it')
      : stands.from === 'here' ? `Shared with ${who} here` : `From ${stands.from.name}`;
    const more = level === null ? '' : `${stands.until === null ? '' : `, until ${day(stands.until)}`}${stands.onlyHere ? ', without the folders in it' : ''}`;
    // Somebody who cannot open it themselves is not told what is in it.
    const leaf = !entry.holds_nodes || entry.level === null || level === null;
    return {
      ...leadOf(entry), id: entry.ref, name, note: note ?? `${why}${more}`, end: level === null ? 'Closed' : WORD[level], dim: level === null, leaf, entry, stands,
      ...(leaf && entry.level !== null && { to: address(entry) }),
    };
  };
}

/** What is straight inside of a folder, and may differ from it. */
function Inside({ of, whose }: { of: Place; whose: Whose }) {
  const { items, loading, more } = useInside(of.entry.ref);
  const row = useRow(whose);
  const doing = usePlaceActs();
  if (loading) return <Loading />;
  if (items.length === 0) return <Text quiet small>Nothing is in it yet.</Text>;
  const rows = items.filter((one) => one.kind !== 'user').map((one) => row(one, standsIn(one, { ...of.stands, name: of.name }, whose.given)));
  return (
    <>
      <List label={`In ${of.name}`} rows={rows} acts={doing} unfold={(one) => <Inside of={one} whose={whose} />} />
      {more && <Text quiet small>There is more in it. Open the folder to see all of it.</Text>}
    </>
  );
}

/** The folder of an avatar. A face would push its name out of line with the others. */
const asFolder = (one: Place): Place => (one.entry.kind === 'user' ? { ...one, face: undefined, icon: Folder } : one);

/** `through` is a key for a script, which may have less than the avatar. Without it,
 * this is about the avatar itself. */
export function CanOpen({ page: { who, user, self, free, me, map, own: has }, node, through }: { page: AccountPage; node: Entry; through?: Connection | undefined }) {
  const { items: given, loading } = useList('given', { user: who, limit: 500 });
  const shares = useMemo(() => new Map(given.map(({ entry, share }) => [entry.ref as string, share])), [given]);
  const only = through?.limits.only?.map((id) => refOf(id)) ?? null;
  // The folders a script was held to. What the avatar has in them is asked for one by
  // one, because it can come from any folder above.
  const chosen = useAskAll('get', (only ?? []).map((ref) => ({ ref })));
  const access = useAskAll('get_access', (only ?? []).map((ref) => ({ ref })));
  const name = user?.name ?? '';
  const whose: Whose = { who: through ? (self ? 'you' : name) : self ? 'you' : name, given: shares, through };
  const row = useRow(whose);
  const doing = usePlaceActs();
  const { day } = useWords();
  // The page says so in a sentence, and then nothing is open.
  if (!user || user.state === 'off' || through?.on === false) return null;
  const title = through ? `What ${through.name} can open` : self ? 'What you can open' : `What ${name} can open`;
  if (loading) return <Section title={title}><Loading /></Section>;

  const own = row(node, { level: 'admin', from: 'here', onlyHere: false, until: null }, { name: self ? 'Your own folder' : `${name}'s own folder`, note: node.level === null ? `Only for ${name}` : `It belongs to ${self ? 'you' : name}` });
  /** What is in a place and stays closed all the same. Nobody would look for it by
   * unfolding everything. */
  const except = (entry: Entry): string => {
    const spot = map && flat(map).find((one) => one.id === nodeOf(entry.ref));
    const out = spot ? keptOut(spot, (id) => has(id).level !== null || id === who).map((one) => called(map, one.id, who)) : [];
    return out.length === 0 ? '' : `, except ${listed(out, { most: 3 })}`;
  };
  const everywhere = given.find(({ entry }) => entry.ref === me?.top.ref);
  const rows = only === null
    ? [asFolder(own), ...given.map(({ entry, share }) => {
      const way = entry.above.slice(entry.above[0]?.ref === me?.top.ref ? 1 : 0).map((up) => up.name).join(' / ');
      const at = asFolder(row(entry, standsAt(share)));
      if (entry.ref === me?.top.ref) return { ...at, note: `Everything in it${share.until === null ? '' : `, until ${day(share.until)}`}${share.only_here ? ', without the folders' : except(entry)}` };
      return { ...at, note: `${String(at.note)}${share.only_here ? '' : except(entry)}`, ...(way && { aside: `in ${way}` }) };
    })]
    : only.flatMap((_, i) => {
      const entry = chosen[i]?.data;
      const mine = hasIn(access[i]?.data, who);
      return entry ? [row(entry, { level: mine.level, from: 'here', onlyHere: false, until: through?.until ?? null }, { note: `Chosen for ${through?.name ?? ''}` })] : [];
    });
  const closed = everywhere ? '' : ` Everything else is closed to ${through ? 'it' : self ? 'you' : free ? 'it' : 'them'}.`;
  return (
    <Section title={title}>
      <List label={title} rows={rows} acts={doing} unfold={(one) => <Inside of={one} whose={whose} />} />
      <Text quiet small>Read opens things. Write also changes them.{through ? '' : ' Admin also decides who gets in.'}{closed}</Text>
    </Section>
  );
}
