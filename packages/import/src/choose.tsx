// "Add, from another service": choose the file, and go on to see what is in it.

import { go, useAddress } from '@node-black/app';
import { type Entry, useClient } from '@node-black/client';
import { Act, ActRow, Dialog, List, Text } from '@node-black/ui';
import { Files, MessagesSquare, NotebookText, SquareKanban, Upload } from 'lucide-react';
import { useState } from 'react';
import { wordsOf } from './use-import.ts';

export function Choose({ folder, onClose }: { folder: Entry; onClose: () => void }) {
  const client = useClient();
  const address = useAddress();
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
  return (
    <Dialog title="From another service" onClose={onClose}>
      <Text>Take your things out over there first, and choose the file you got. You see what is in it before anything is made.</Text>
      <List label="Services" rows={[
        { id: 'slack', name: 'Slack', icon: MessagesSquare, note: 'The .zip from “Export data”. Channels with everything that was said.' },
        { id: 'trello', name: 'Trello', icon: SquareKanban, note: 'The .json from “Print, export and share”. A board becomes a table.' },
        { id: 'notion', name: 'Notion', icon: NotebookText, note: 'The .zip as “Markdown & CSV”. Pages and databases, with their links.' },
        { id: 'google', name: 'Google', icon: Files, note: 'The .zip from Takeout. Documents, calendars and the notes of Keep.' },
      ]} />
      <Text quiet small>{wrong ?? 'The file goes into your own folder, because it can have private conversations in it.'}</Text>
      <ActRow><Act main do={{ label: sent === null ? 'Choose the file' : `Sending, ${sent}%`, icon: Upload, not: () => (sent === null ? undefined : 'It is on its way'), does: pick }} /></ActRow>
    </Dialog>
  );
}
