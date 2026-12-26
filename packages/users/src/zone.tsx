// The time zone of an account: what "today" and "at 9" mean while somebody is
// away. It follows the device they use, until they choose one.

import { useMe } from '@node-black/app';
import { useDo, useGoing } from '@node-black/client';
import { PickOne, say, Section, Text } from '@node-black/ui';
import { useMemo } from 'react';

/** `Europe/Isle_of_Man` for people: `Isle of Man, Europe`. The place comes first,
 * because that is what somebody looks for. */
export const zoneName = (zone: string): string => zone.replaceAll('_', ' ').split('/').reverse().join(', ');

/** Every zone the browser knows, and the ones somebody has anyway. */
function zonesWith(...known: readonly string[]): { id: string; name: string }[] {
  const all = (Intl as { supportedValuesOf?: (key: string) => string[] }).supportedValuesOf?.('timeZone') ?? [];
  return [...new Set([...all, ...known])].map((id) => ({ id, name: zoneName(id) })).sort((a, b) => a.name.localeCompare(b.name, 'en'));
}

export function Zone() {
  const act = useDo();
  const me = useMe();
  const { online } = useGoing();
  const options = useMemo(() => (me ? zonesWith(me.zone) : []), [me?.zone]);
  if (!me) return null;
  const now = me.zone_chosen ? me.zone : null;
  const set = (zone: string | null) => act('set_avatar', { user: me.user.id, zone: zone ?? '' });
  return (
    <Section title="Time zone">
      <PickOne
        label={now ? 'Time zone' : `Like your device: ${zoneName(me.zone)}`} options={options} value={now} clears none="No such place" {...(!online && { not: 'Needs a connection' })}
        onPick={(zone) => {
          set(zone).done.then(() => say(zone ? `Your time zone is ${zoneName(zone)}` : 'Your time zone is that of the device you use', () => { set(now); }), () => {});
        }}
      />
      <Text quiet small>For reminders, quiet hours and what is due today. What you see on a screen goes by the clock of that device.</Text>
    </Section>
  );
}
