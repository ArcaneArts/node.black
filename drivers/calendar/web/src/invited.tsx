// An invitation from somebody here, whose calendar one may not be able to open.
// It goes into a calendar of one's own, and the answer goes back.

import { go, type NoticeBody, toRef } from '@node-black/app';
import { refOf, refToRecord, useAskAll, useClient, useList } from '@node-black/client';
import { Act, ActRow, Facts, Loading, Nothing, PickOne, say, Section, Text, useClock } from '@node-black/ui';
import { CalendarX } from 'lucide-react';
import { useEffect, useMemo, useState } from 'react';
import { zoneClock } from './days.ts';
import { named, type Reply } from './events.ts';
import { whenOf } from './event-panel.tsx';
import { homeOf, postOf, takeIn } from './post.ts';
import { eventsIn } from './read-file.ts';

/** What stands in the list for a calendar that is not there yet. */
const NEW = 'new';

export default function Invited({ text, onClose }: NoticeBody) {
  const post = useMemo(() => postOf(text), [text]);
  if (post?.method === 'REPLY') return <Answered uid={post.uid} text={text} onClose={onClose} />;
  return <Invitation text={text} uid={post?.uid ?? ''} off={post?.method === 'CANCEL'} onClose={onClose} />;
}

/** Somebody's answer belongs with the event. */
function Answered({ uid, text, onClose }: { uid: string; text: string; onClose: () => void }) {
  const client = useClient();
  useEffect(() => {
    const home = homeOf(uid);
    onClose();
    if (!home) return;
    go(toRef(refToRecord(home.calendar, 'event', home.event)));
    takeIn(client, home.calendar, text).catch((e: Error) => say(e.message));
  }, [client, uid, text, onClose]);
  return <Loading />;
}

function Invitation({ text, uid, off, onClose }: { text: string; uid: string; off: boolean; onClose: () => void }) {
  const client = useClient();
  const { timeZone, hour12 } = useClock();
  const [one] = useMemo(() => eventsIn(text, zoneClock(timeZone)) ?? [], [text, timeZone]);
  const { items, loading } = useList('find', { kind: 'calendar' });
  const mine = useMemo(() => named(items, client.me).filter((it) => it.level === 'write' || it.level === 'admin'), [items, client.me]);
  // Where it is already, so a change goes to the same place.
  const there = useAskAll('query', useMemo(() => mine.map((it) => ({ ref: it.ref, query: { kind: 'event', only: [{ field: 'uid', is: 'equal' as const, value: uid }], limit: 1 } })), [mine, uid]));
  const known = mine.find((_, i) => (there[i]?.data?.items.length ?? 0) > 0);
  const [picked, setPicked] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const own = mine.find((it) => it.above.some((folder) => folder.ref === refOf(client.me)));
  // Whoever can open the calendar it is in answers there. A copy would only
  // stand beside it.
  const home = useMemo(() => homeOf(uid), [uid]);
  const ours = home && !known && items.some((it) => it.ref === home.calendar) ? home : null;
  // Never by itself into a calendar of others, who would all see it.
  const into = known ?? mine.find((it) => it.ref === picked) ?? own ?? null;
  if (loading || there.some((it) => it.loading)) return <Loading />;
  if (off && !known) return <Nothing title={ours ? 'It is crossed out already' : 'It is not in your calendars'} icon={CalendarX} act={{ label: 'All right', does: onClose }}>There is nothing to take out.</Nothing>;

  const take = async (said: Reply | null) => {
    setBusy(true);
    const answer = (ref: string, on: string) => client.do('call', { ref, action: 'answer', on, input: { answer: said } }, { quiet: true }).done;
    try {
      if (ours && said) {
        await answer(ours.calendar, ours.event);
        onClose();
        say(`You said ${said}`);
        return go(toRef(refToRecord(ours.calendar, 'event', ours.event)));
      }
      const made = into ?? (await client.do('create', { in: refOf(client.me), name: 'calendar', kind: 'calendar', rename: true }, { quiet: true }).done).entry;
      const { ids: [id], left_out: [why] } = await takeIn(client, made.ref, text);
      if (id === undefined) throw new Error(why ?? 'There was nothing in it to take in');
      if (said) await answer(made.ref, id);
      onClose();
      say(said ? `You said ${said}. It is in ${made.name}` : `It is crossed out in ${made.name}`);
      go(toRef(refToRecord(made.ref, 'event', id)));
    } catch (e) {
      say(e instanceof Error ? e.message : String(e));
      setBusy(false);
    }
  };
  const not = () => (busy ? 'It is on its way' : undefined);
  return (
    <>
      <Facts facts={one ? [
        { name: 'What', value: one.title },
        { name: 'When', value: `${whenOf(one, hour12)}${one.repeats ? ', repeats' : ''}` },
        ...(one.place ? [{ name: 'Place', value: one.place }] : []),
      ] : []} />
      {known ? <Text quiet>It is in {known.name} already.</Text>
        : !ours && <Section title="Put it in" quiet><PickOne label="Put it in" value={into?.ref ?? NEW} onPick={setPicked} options={[...(own ? [] : [{ id: NEW, name: 'A new calendar of yours' }]), ...mine.map((it) => ({ id: it.ref, name: it.name }))]} /></Section>}
      <ActRow>
        {off ? <Act main do={{ label: 'Cross it out', icon: CalendarX, not, does: () => void take(null) }} /> : (
          <>
            <Act main do={{ label: 'Yes', not, does: () => void take('yes') }} />
            <Act do={{ label: 'Maybe', not, does: () => void take('maybe') }} />
            <Act do={{ label: 'No', not, does: () => void take('no') }} />
          </>
        )}
      </ActRow>
    </>
  );
}
