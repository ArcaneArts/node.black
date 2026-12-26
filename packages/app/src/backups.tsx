// Where the backups go and how they are doing, and the key that everything is encrypted
// with. The key itself is only ever shown on the computer that runs the server.

import { type BackupPlace, useAsk, useClient, useDo, useGoing } from '@node-black/client';
import { Act, ActRow, type Acts, Ago, Code, Dialog, Form, List, type Row, say, Section, show, Strip, Text, useWords } from '@node-black/ui';
import { CloudUpload, DatabaseBackup, HardDrive, KeyRound, Pencil, Plus, Server, Trash2 } from 'lucide-react';
import { Fragment, useEffect, useState } from 'react';
import { againOf, calledOf, fieldsOf, givenOf, startOf, wrongIn } from './backup-place.ts';

const ICONS = { folder: HardDrive, s3: CloudUpload, sftp: Server };
/** How often this asks again. A backup is made in the background, and nothing says when
 * it is done. */
const AGAIN = 5000;

const every = (minutes: number) => (minutes % 60 > 0 ? `every ${minutes} minutes` : minutes === 60 ? 'every hour' : minutes === 1440 ? 'every day' : `every ${minutes / 60} hours`);
const capital = (text: string) => text.slice(0, 1).toUpperCase() + text.slice(1);

/** Which one it is, where nothing else says it. */
const whole = (place: BackupPlace) => Object.values(calledOf(place)).join(' on ');

/** What there is to know about a place in a line. */
function noteOf(place: BackupPlace): string {
  const { on } = calledOf(place);
  const line = capital([on && `on ${on}`, every(place.every), place.states === 1 ? '1 moment to go back to' : `${place.states} moments to go back to`].filter(Boolean).join(', '));
  if (place.same_disk) return `${line}. On the same disk as everything else, so if that breaks, both are gone`;
  if (place.keeps_all) return `${line}. This key may not remove anything there, so old moments stay`;
  return line;
}

export function Backups() {
  const act = useDo();
  const client = useClient();
  const { online } = useGoing();
  const { ago } = useWords();
  const { data } = useAsk('get_backups', {});
  useEffect(() => {
    const again = setInterval(() => client.again('get_backups', {}), AGAIN);
    return () => clearInterval(again);
  }, [client]);
  // Some servers make none, and there is nothing to say about them.
  if (!data) return null;
  const { places } = data;
  const not = () => (online ? undefined : 'Needs a connection');
  const now = {
    label: 'Make one now', icon: DatabaseBackup, not,
    does: () => { act('backup_now', {}, { quiet: true }).done.then(() => say('A backup is being made'), () => {}); },
  };
  const placeOf = (row: Row) => places.find((one) => one.path === row.id);
  const acts: Acts<Row> = [
    {
      id: 'backup.change', label: 'Change', icon: Pencil, not,
      does: (row) => {
        const place = placeOf(row);
        if (place) show((close) => <Place place={place} onClose={close} />);
      },
    },
    {
      id: 'backup.remove', label: 'Stop using it', icon: Trash2, not,
      does: (row) => {
        const place = placeOf(row);
        if (!place) return;
        const back = () => { client.do('add_backup', againOf(place)).done.then(() => say(`Backups go to ${row.name} again`), () => {}); };
        act('remove_backup', { path: place.path }).done.then(() => say(`No more backups go to ${row.name}. What is there stays`, back), () => {});
      },
    },
  ];
  const away = places.filter((one) => one.way !== 'folder');
  return (
    <>
      <Section title="Backups" act={places.length > 0 && <Act plain do={now} />}>
        {data.troubles.map((what) => <Strip key={what} tone="trouble">{what}</Strip>)}
        {places.map((one) => one.failing && <Strip key={one.path} tone="trouble" title={`${whole(one)} does not work.`}>{`Since ${ago(one.failing.since)}: ${one.failing.why.replace(`${one.path}: `, '')}`}</Strip>)}
        {places.length > 0 ? (
          <List
            label="Where backups go" acts={acts}
            rows={places.map((one): Row => ({ id: one.path, name: calledOf(one).name, icon: ICONS[one.way], end: one.good ? <Ago at={one.good} /> : 'None yet', note: noteOf(one) }))}
          />
        ) : <Text>Nothing makes backups of this organization yet. If its disk breaks, everything is gone.</Text>}
        {places.length > 0 && away.length === 0 && <Text quiet>All of them are in the same place as the server. One in a bucket or on another server is still there after a fire.</Text>}
        <ActRow><Act do={{ label: 'Add a place', icon: Plus, not, does: () => { show((close) => <Place onClose={close} />); } }} /></ActRow>
      </Section>
      <Section title="The key">
        {!data.key_saved && <Strip title="It is only on the server.">If that is lost, nobody can open these files or a backup again, not even you.</Strip>}
        <Text>Files and backups are encrypted with one key. To keep a copy, type <Code>nbk key</Code> in a terminal on the server and write down what it shows, or put it in a password manager. Then type <Code>nbk key --saved</Code>.</Text>
        {away.length > 0 && <Text>To get everything back on a new computer you need that key, the password for a backup, and where it is: {away.map((one, n) => <Fragment key={one.path}>{n > 0 && ' or '}<Code>{one.path}</Code></Fragment>)}. Keep them together, and somewhere else than the server.</Text>}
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

/** Asks where backups should go, or how to sign in at a place that is there. */
function Place({ place, onClose }: { place?: BackupPlace; onClose: () => void }) {
  const client = useClient();
  const fields = fieldsOf(place);
  const [start] = useState(() => startOf(place));
  const name = place && calledOf(place).name;
  return (
    <Dialog title={name ? `Backups to ${name}` : 'Add a place for backups'} stays onClose={onClose}>
      <Form
        fields={fields} start={start} does={place ? 'Save' : 'Add'} onCancel={onClose}
        onSave={async (values) => {
          try {
            await client.do('add_backup', givenOf(values, place), { quiet: true }).done;
            onClose();
            say(place ? 'Saved. A backup is being made' : 'The first backup is being made');
            return undefined;
          } catch (e) {
            return wrongIn(e, fields, { ...values, way: place?.way ?? values.way });
          }
        }}
      >
        <Text quiet>Everything is encrypted before it leaves this server, also the names. The key for that is never sent there.</Text>
      </Form>
    </Dialog>
  );
}
