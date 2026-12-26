// Settings of the whole organization, for its Admins. What belongs to one folder
// or one avatar is on the page of that.

import { useAsk, useDo, useGoing } from '@node-black/client';
import { Act, ActRow, type Acts, Dialog, Form, Go, List, Loading, Nothing, type Row, say, Screen, Section, show, size, Switch, Text, Used, useWords } from '@node-black/ui';
import { Plus, Server } from 'lucide-react';
import { Backups } from './backups.tsx';
import { DefaultColors } from './colors.tsx';
import { useOfflineStrip } from './node-screen.tsx';
import { toPath, toRef } from './route.ts';
import { useMe } from './setup.tsx';

const OFFLINE = 'Needs a connection';

export default function Organization() {
  const me = useMe();
  const strip = useOfflineStrip();
  return (
    <Screen title="Settings" back={{ to: toPath('/'), name: me?.top.name ?? 'the top' }} strip={strip} room="reading">
      {!me ? <Loading /> : me.level !== 'admin' ? <Nothing title="Only an Admin of everything can open this">Your own settings are on your page.</Nothing> : (
        <>
          <Stored top={me.top.ref} />
          <Deciding top={me.top} self={me.user.id} />
          <DefaultColors name={me.top.name} />
          <Direct />
          <Servers top={me.top.ref} />
          <Backups />
        </>
      )}
    </Screen>
  );
}

/** Whether computers in the same network pass files to each other. */
function Direct() {
  const act = useDo();
  const { online } = useGoing();
  const { data } = useAsk('get_choices', {});
  if (!data) return null;
  const turn = (on: boolean) => {
    const it = act('set_defaults', { values: { 'files/direct': on ? null : false } });
    it.done.then(() => say(on ? 'Computers pass files directly again' : 'All files come from the server now', it.undo), () => {});
  };
  return (
    <Section title="Computers">
      <Switch
        name="Pass files directly" on={data.defaults['files/direct'] !== false} onSwitch={turn} not={online ? undefined : OFFLINE}
        note="Computers in the same private network give each other large files, so that not everybody gets them over the internet. This server still decides who gets what. Off counts for everybody."
      />
    </Section>
  );
}

function Stored({ top }: { top: string }) {
  const { data } = useAsk('get_usage', { ref: top });
  if (!data) return null;
  const [most, rest] = [data.inside.slice(0, 7), data.inside.slice(7)];
  const beside = [data.old > 0 && `${size(data.old)} in older versions`, data.trash > 0 && `${size(data.trash)} in the trash`].filter((one) => one !== false);
  return (
    <Section title="What it takes up">
      <Used
        limit={data.quota}
        parts={[
          ...most.map((one) => ({ id: one.ref, name: one.name, size: one.bytes, to: toRef(one.ref) })),
          ...(rest.length > 0 ? [{ id: 'rest', name: `${rest.length} more`, size: rest.reduce((sum, one) => sum + one.bytes, 0) }] : []),
        ]}
      />
      <Text quiet small>{beside.length > 0 && `Of this, ${beside.join(' and ')}. `}What people keep in their own folders is not counted.</Text>
    </Section>
  );
}

function Deciding({ top, self }: { top: { ref: string; name: string }; self: string }) {
  const { day } = useWords();
  const { data } = useAsk('get_access', { ref: top.ref });
  if (!data) return null;
  const rows = data.users.filter((one) => one.level === 'admin').map((one): Row => ({
    id: one.user.id, face: one.user.id, name: one.user.name, to: toRef(`node:${one.user.id}`),
    ...(one.user.id === self && { aside: 'You' }), ...(one.here?.until && { note: `Until ${day(one.here.until)}` }),
  }));
  return (
    <Section title="Who decides about everything" act={<Go quiet to={`${toPath('/')}?share=${top.ref}`}>Change</Go>}>
      <List label="Who decides about everything" rows={rows} />
      <Text quiet small>Admins of {top.name}. They can open every folder and this page, and not what other people keep in their own folders.</Text>
    </Section>
  );
}

function Servers({ top }: { top: string }) {
  const act = useDo();
  const { online } = useGoing();
  const { data } = useAsk('get_settings', { ref: top });
  if (!data) return null;
  const not = () => (online ? undefined : OFFLINE);
  const { servers } = data;
  const acts: Acts<Row> = [{
    id: 'server.remove', label: 'Remove', not,
    does: (on) => {
      const it = act('allow_servers', { servers: servers.filter((one) => one !== on.id) });
      it.done.then(() => say(`${on.name} cannot be reached any more`, it.undo), () => {});
    },
  }];
  return (
    <Section title="Servers in your own network">
      <Text quiet>A mailbox, a calendar or a folder that you connect may be anywhere on the internet. One in your own network, such as at home or in the office, can only be reached if its server is on this list.</Text>
      {servers.length > 0 && <List label="Servers in your own network" rows={servers.map((one): Row => ({ id: one, name: one, icon: Server }))} acts={acts} />}
      <ActRow><Act do={{ label: 'Add a server', icon: Plus, not, does: () => { show((close) => <AddServer servers={servers} onClose={close} />); } }} /></ActRow>
    </Section>
  );
}

function AddServer({ servers, onClose }: { servers: readonly string[]; onClose: () => void }) {
  const act = useDo();
  return (
    <Dialog title="Add a server" onClose={onClose}>
      <Form
        fields={[{ id: 'servers', name: 'Name or address', holds: 'text', required: true, example: 'nas.home.arpa', help: 'With a port, only that one is opened: 192.168.1.10:993' }]}
        does="Add" onCancel={onClose}
        onSave={async (now) => {
          const server = String(now.servers ?? '').trim();
          if (servers.includes(server)) return { servers: 'It is on the list already' };
          const it = act('allow_servers', { servers: [...servers, server] }, { quiet: true });
          await it.done;
          say(`${server} can be reached now`, it.undo);
          onClose();
        }}
      />
    </Dialog>
  );
}
