// How the backups are doing, and the key that everything is encrypted with. Where
// backups go and what the key is, only the computer that runs the server says: whoever
// could change that from a browser could take everything along.

import { useAsk, useClient, useDo, useGoing } from '@node-black/client';
import { Act, Ago, Code, List, type Row, say, Section, Strip, Text, useWords } from '@node-black/ui';
import { DatabaseBackup, HardDrive, KeyRound } from 'lucide-react';
import { useEffect, useState } from 'react';

/** How long somebody who asked for a backup sees at once that it is there, in
 * milliseconds. A first one can take hours, and the page says so later as well. */
const LOOKS = 10 * 60_000;

export function Backups() {
  const act = useDo();
  const { online } = useGoing();
  const { ago } = useWords();
  const client = useClient();
  const { data } = useAsk('get_backups', {});
  // Nobody is told when one is done. So whoever pressed for it looks until it is.
  const [asked, setAsked] = useState<{ at: number; until: readonly (number | null)[] } | null>(null);
  const good = data?.places.map((one) => one.good) ?? [];
  const isDone = asked !== null && (data?.places ?? []).every((one, i) => one.good !== asked.until[i] || one.failing);
  useEffect(() => {
    if (!asked || isDone) return;
    const timer = setInterval(() => {
      if (Date.now() - asked.at > LOOKS) setAsked(null);
      else client.again('get_backups', {});
    }, 1500);
    return () => clearInterval(timer);
  }, [client, asked, isDone]);
  // Some servers make none, and there is nothing to say about them.
  if (!data) return null;
  const { places } = data;
  const now = {
    label: 'Make one now', icon: DatabaseBackup, not: () => (online ? undefined : 'Needs a connection'),
    does: () => { act('backup_now', {}, { quiet: true }).done.then(() => { setAsked({ at: Date.now(), until: good }); say('A backup is being made'); }, () => {}); },
  };
  const every = (minutes: number) => (minutes % 60 > 0 ? `Every ${minutes} minutes` : minutes === 60 ? 'Every hour' : `Every ${minutes / 60} hours`);
  return (
    <>
      <Section title="Backups" act={places.length > 0 && <Act plain do={now} />}>
        {data.troubles.map((what) => <Strip key={what} tone="trouble">{what}</Strip>)}
        {places.map((one) => one.failing && <Strip key={one.path} tone="trouble" title={`${one.path} does not work.`}>{`Since ${ago(one.failing.since)}: ${one.failing.why}`}</Strip>)}
        {places.length > 0 ? (
          <List
            label="Where backups go"
            rows={places.map((one): Row => ({
              id: one.path, name: one.path, icon: HardDrive, end: one.good ? <Ago at={one.good} /> : 'None yet',
              note: `${every(one.every)}, ${one.states === 1 ? '1 moment' : `${one.states} moments`} to go back to`,
            }))}
          />
        ) : <Text>Nothing makes backups of this organization yet. If its disk breaks, everything is gone.</Text>}
        <Text quiet small>Backups are set up in a terminal on the computer that runs the server: <Code>nbk backup add</Code> and a folder, best on another disk.</Text>
      </Section>
      <Section title="The key">
        {!data.key_saved && <Strip title="It is only on the server.">If that is lost, nobody can open these files or a backup again, not even you.</Strip>}
        <Text>Files and backups are encrypted with one key. To keep a copy, type <Code>nbk key</Code> in a terminal on the server and write down what it shows, or put it in a password manager. Then type <Code>nbk key --saved</Code>.</Text>
        <List label="The key" rows={[{ id: 'key', name: data.key_at, icon: KeyRound, note: data.key_apart ? 'On another disk than the files' : 'On the same disk as the files' }]} />
        <Text quiet small>{data.key_apart
          ? 'The server only starts while that disk is there. Whoever takes the whole computer has both.'
          : <>Whoever gets this disk or the whole computer has the key as well. To keep it on another disk, such as a USB stick that is only there when the server starts: <Code>nbk key --move-to</Code> and a file.</>}</Text>
        {data.encrypting && <Text quiet small>Files from before are being encrypted right now. Everybody can go on working.</Text>}
        <Text quiet small>Not encrypted are names, messages, calendars, tables, repositories, and the copy of all text that search keeps. For those, let the computer encrypt its whole disk: FileVault on a Mac, BitLocker on Windows, LUKS on Linux.</Text>
      </Section>
    </>
  );
}
