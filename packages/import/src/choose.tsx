// "Add, from another service": which one, how to get the file there, and then on to
// what is in it.

import { go, useAddress } from '@node-black/app';
import { type Entry, useClient } from '@node-black/client';
import { Act, ActRow, Dialog, List, Prose, Text } from '@node-black/ui';
import { type LucideIcon, MessagesSquare, NotebookText, SquareKanban, Upload } from 'lucide-react';
import { useState } from 'react';
import { asList, SERVICES, type ServiceId } from './steps.ts';
import { wordsOf } from './use-import.ts';

const ICONS: Record<ServiceId, LucideIcon> = { notion: NotebookText, slack: MessagesSquare, trello: SquareKanban };

export function Choose({ folder, onClose }: { folder: Entry; onClose: () => void }) {
  const client = useClient();
  const address = useAddress();
  const [at, setAt] = useState<ServiceId | null>(null);
  const [sent, setSent] = useState<number | null>(null);
  const [wrong, setWrong] = useState<string>();
  const send = async (file: File) => {
    setSent(0);
    setWrong(undefined);
    try {
      // Into their own folder, and not into this one: it can have more in it
      // than others here may see.
      const it = await client.wire.run('create', { in: `node:${client.me}`, name: file.name, rename: true }, { bytes: file, onProgress: (now, all) => setSent(Math.round((now / all) * 100)) });
      onClose();
      go(address(it.entry, { query: `bring&to=${encodeURIComponent(folder.ref)}` }));
    } catch (e) {
      setSent(null);
      setWrong(wordsOf(e));
    }
  };
  const pick = () => {
    const input = document.createElement('input');
    input.type = 'file';
    input.accept = '.zip,.json';
    input.onchange = () => { const [file] = input.files ?? []; if (file) void send(file); };
    input.click();
  };
  const one = SERVICES.find((service) => service.id === at);
  const file = (
    <>
      <Text quiet small>{wrong ?? 'You see what is in the file before anything is made. It goes into your own folder, because it can have private things in it.'}</Text>
      <ActRow><Act main={one !== undefined} do={{ label: sent !== null ? `Sending, ${sent}%` : one ? 'Choose the file' : 'I have the file already', icon: Upload, not: () => (sent === null ? undefined : 'It is on its way'), does: pick }} /></ActRow>
    </>
  );
  if (one) {
    return (
      <Dialog title={`From ${one.name}`} onBack={() => setAt(null)} onClose={onClose}>
        <Prose text={asList(one)} />
        <Prose text={`${one.know} [What ${one.name} says about it](${one.help})`} />
        {file}
      </Dialog>
    );
  }
  return (
    <Dialog title="From another service" onClose={onClose}>
      <Text>Where are your things now? We show you how to take them out there.</Text>
      <List label="Services" onOpen={({ id }) => setAt(id)} rows={SERVICES.map(({ id, name, note }) => ({ id, name, note, icon: ICONS[id] }))} />
      {file}
    </Dialog>
  );
}
