import { Bold, Italic, KeyRound, ListChecks, Plus, Share2 } from 'lucide-react';
import { Act, ActMenu, ActRow, acts, Dialog, DropArea, Form, show, Text, Toolbar } from '../../src/index.ts';
import type { Specimen } from '../bench.ts';
import { adding, node, nodeActs, TREE } from '../sample.tsx';

const [, , , , hero] = TREE;
const marks = acts()('mark', {
  bold: { label: 'Bold', icon: Bold, keys: 'Mod+B', on: () => true, does: () => {} },
  italic: { label: 'Italic', icon: Italic, keys: 'Mod+I', on: () => false, does: () => {} },
  list: { label: 'Checklist', icon: ListChecks, does: () => {} },
});

export const DO: Specimen[] = [
  { of: 'Act', state: 'main, normal, quiet, plain', draw: () => <ActRow><Act main do={{ label: 'Connect', icon: Plus, does: () => {} }} /><Act do={{ label: 'Share', icon: Share2, does: () => {} }} /><Act quiet do={{ label: 'Share', icon: Share2, does: () => {} }} /><Act plain do={{ label: 'Undo', does: () => {} }} /></ActRow> },
  { of: 'Act', state: 'not allowed, and busy', draw: () => <ActRow><Act main do={{ label: 'Merge', not: () => 'Needs Write', does: () => {} }} /><Act busy do={{ label: 'Sending', does: () => {} }} /></ActRow> },
  { of: 'Act', state: 'from a list of actions', draw: () => hero && <ActRow><Act do={node.share} on={hero} /><Act do={node.rename} on={hero} /></ActRow> },
  { of: 'ActRow', state: 'two, sharing the width on a phone', draw: () => hero && <ActRow><Act main do={node.open} on={hero} /><Act do={node.share} on={hero} /></ActRow> },
  { of: 'ActMenu', state: 'three dots, and with a name', draw: () => hero && <ActRow><ActMenu acts={nodeActs} on={hero} about={hero.name} /><ActMenu main label="Add" icon={Plus} about="Add" acts={[adding.files, adding.folder, adding.document]} on={undefined} /></ActRow> },
  { of: 'Toolbar', state: 'one is on', draw: () => <Toolbar label="Marks" acts={[marks.bold, marks.italic, '-', marks.list]} on={undefined} /> },
  { of: 'Dialog', state: 'press to open', draw: () => <ActRow><Act do={{ label: 'Open a dialog', icon: KeyRound, does: () => { show((close) => <Dialog title="A key for a script" onClose={close}><Form fields={[{ id: 'name', name: 'Name', holds: 'text', required: true, example: 'backup script' }]} does="Make the key" onCancel={close} onSave={() => close()} /></Dialog>); } }} /></ActRow> },
  { of: 'DropArea', state: 'drag a file here', draw: () => <DropArea onFiles={() => {}}><Text quiet>Files can be dropped anywhere on this.</Text></DropArea> },
];
