// An invitation from somebody here, whose calendar one may not be able to open.
// It goes into a calendar of one's own, and the answer goes back.

import { go, type NoticeBody, toRef } from '@node-black/app';
import { refOf, refToRecord, useAskAll, useClient, useList } from '@node-black/client';
import { Act, ActRow, Facts, Loading, Nothing, PickOne, say, Section, Text, useClock } from '@node-black/ui';
import { CalendarDays, CalendarX } from 'lucide-react';
import { useEffect, useMemo, useState } from 'react';
import { zoneClock } from './days.ts';
import { named, type Reply } from './events.ts';
import { whenOf } from './event-panel.tsx';
import { homeOf, postOf, takeIn } from './post.ts';
import { eventsIn } from './read-file.ts';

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
  const into = known ?? mine.find((it) => it.ref === picked) ?? own ?? mine[0];
  if (loading || there.some((it) => it.loading)) return <Loading />;
  if (off && !known) return <Nothing title="It is not in your calendars" icon={CalendarX} act={{ label: 'All right', does: onClose }}>There is nothing to take out.</Nothing>;
  if (!into) return <Nothing title="No calendar to put it in" icon={CalendarDays}>Make one in the Calendar app first, and open this again.</Nothing>;

  const take = async (said: Reply | null) => {
    setBusy(true);
    try {
      const { ids: [id], left_out: [why] } = await takeIn(client, into.ref, text);
      if (id === undefined) throw new Error(why ?? 'There was nothing in it to take in');
      if (said) await client.do('call', { ref: into.ref, action: 'answer', on: id, input: { answer: said } }, { quiet: true }).done;
      onClose();
      say(said ? `You said ${said}. It is in ${into.name}` : `It is crossed out in ${into.name}`);
      go(toRef(refToRecord(into.ref, 'event', id)));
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
        : mine.length > 1 && <Section title="Put it in" quiet><PickOne label="Put it in" value={into.ref} onPick={setPicked} options={mine.map((it) => ({ id: it.ref, name: it.name }))} /></Section>}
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
