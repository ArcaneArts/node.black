// Importing a CSV file. First comes what would be made of it, and nothing
// happens until somebody has seen that.

import { type Client, nodeOf, Problem, refOf } from '@node-black/client';
import { Act, count, Dialog, Form, List, PickOne, say, show, Strip, Text } from '@node-black/ui';
import { useState } from 'react';
import { columnsFrom, type Looked, targetOf, targetsIn, textOf, twice } from './csv.ts';
import { type Field, typed } from './model.ts';

/** Larger files are uploaded and read by the server. */
const LARGE = 4_000_000;

interface About { client: Client; ref: string; fields: readonly Field[] }
type Source = { text: string } | { file: string };

export const importCsv = (about: About): void => { show((close) => <Choose {...about} node={about.ref} onClose={close} />); };

function Choose({ client, node, fields, onClose }: Omit<About, 'ref'> & { node: string; onClose: () => void }) {
  return (
    <Dialog title="Import a CSV file" stays onClose={onClose}>
      <Form
        fields={[{ id: 'file', name: 'File', holds: 'blob', required: true, help: 'Excel, Numbers and Google Sheets can save one. You see what becomes of it before anything happens.' }]}
        does="Look at it" onCancel={onClose}
        onSave={async ({ file }) => {
          if (!(file instanceof File)) return { file: 'Choose a file' };
          try {
            const source: Source = file.size > LARGE ? { file: (await client.wire.run('upload', {}, { bytes: file })).id } : { text: textOf(new Uint8Array(await file.arrayBuffer())) };
            const { reply } = await client.wire.run('call', { ref: refOf(nodeOf(node)), action: 'read_csv', input: { ...source } });
            const looked = reply as Looked;
            if (looked.rows === 0) return { file: 'There are no rows in it' };
            onClose();
            show((close) => <Preview client={client} node={node} fields={fields} name={file.name} source={source} looked={looked} onClose={close} />);
          } catch (e) {
            return { file: e instanceof Error ? e.message : String(e) };
          }
          return undefined;
        }}
      />
    </Dialog>
  );
}

function Preview({ client, node, fields, name, source, looked, onClose }: Omit<About, 'ref'> & { node: string; name: string; source: Source; looked: Looked; onClose: () => void }) {
  const [chosen, setChosen] = useState<Readonly<Record<number, string>>>({});
  const [busy, setBusy] = useState(false);
  const [wrong, setWrong] = useState('');
  const columns = columnsFrom(looked.columns, chosen);
  const both = twice(columns);
  const targets = targetsIn(fields, (one) => typed(one) && !['relation', 'link', 'files'].includes(one.type));
  const bring = async () => {
    setBusy(true);
    setWrong('');
    const it = client.do('call', { ref: refOf(nodeOf(node)), action: 'import_csv', input: { ...source, columns } }, { quiet: true });
    try {
      const { reply } = (await it.done) as { reply?: { added?: number; refused_count?: number } };
      onClose();
      const left = reply?.refused_count ?? 0;
      say(`${count(reply?.added ?? looked.rows, 'row')} came in${left > 0 ? `. ${count(left, 'cell')} did not fit and kept their text` : ''}`, it.undo);
    } catch (e) {
      setBusy(false);
      setWrong(e instanceof Problem || e instanceof Error ? e.message : String(e));
    }
  };
  return (
    <Dialog
      title={name} wide stays onClose={onClose}
      foot={<><Act do={{ label: 'Cancel', does: onClose }} /><Act main busy={busy} do={{ label: `Import ${count(looked.rows, 'row')}`, not: () => (both ? 'Two go into one column' : undefined), does: () => { void bring(); } }} /></>}
    >
      {wrong && <Strip tone="trouble" title="This did not work.">{wrong}</Strip>}
      {both && <Strip tone="attention" title={`Two columns of the file go into ${fields.find((one) => one.id === both)?.name ?? both}.`}>Leave one of them out, or make it a new column.</Strip>}
      <Text quiet>What becomes of each column of the file:</Text>
      <List
        label="Columns of the file" few={looked.columns.length}
        rows={looked.columns.map((one, i) => {
          const value = chosen[i] ?? targetOf(one);
          return {
            id: String(i), name: one.name, note: one.examples.length > 0 ? one.examples.join(', ') : 'Empty', dim: value === 'skip',
            end: <PickOne label={`What ${one.name} becomes`} options={targets} value={value} onPick={(id) => setChosen({ ...chosen, [i]: id ?? 'skip' })} />,
          };
        })}
      />
    </Dialog>
  );
}
