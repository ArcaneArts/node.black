import { type Action, ActMenu, type Acts, Dialog, Form, say, show, Toolbar } from '@node-black/ui';
import { Bold, Columns3, Image, Italic, Link, List, ListOrdered, Plus, Redo2, Rows3, Strikethrough, Table, Trash2, Type, Underline, Undo2, Unlink } from 'lucide-react';
import type { Command, Mark, Now, Style } from './line.ts';

/** As wide as the text on a sheet of paper, in points. */
const WIDEST = 450;
const LARGEST = 20 << 20;
const PICTURES = { 'image/png': true, 'image/jpeg': true, 'image/gif': true } as const;
type PictureKind = keyof typeof PICTURES;
const isPicture = (type: string): type is PictureKind => type in PICTURES;

/** Simple formatting, and nothing that a small editor would do badly. */
export function WordBar({ now, styles, run }: { now: Now; styles: readonly Style[]; run: (command: Command) => void }) {
  const not = (what: string) => () => (now.cannot.includes(what) ? 'Not here' : undefined);
  const mark = (id: Mark, label: string, icon: Action['icon'], keys?: string): Action => ({ id: `word.${id}`, label, icon, keys, on: () => now.marks.includes(id), not: not('mark'), does: () => run({ do: 'mark', mark: id }) });
  const tools: Acts = [
    { id: 'word.undo', label: 'Undo', icon: Undo2, keys: 'Mod+Z', not: () => (now.undo ? undefined : 'Nothing to undo'), does: () => run({ do: 'undo' }) },
    { id: 'word.redo', label: 'Redo', icon: Redo2, not: () => (now.redo ? undefined : 'Nothing to redo'), does: () => run({ do: 'redo' }) },
    '-',
    mark('bold', 'Bold', Bold, 'Mod+B'), mark('italic', 'Italic', Italic, 'Mod+I'), mark('underline', 'Underline', Underline, 'Mod+U'), mark('strike', 'Strike through', Strikethrough),
    '-',
    { id: 'word.bullets', label: 'List', icon: List, on: () => now.list === 'bullets', not: not('list'), does: () => run({ do: 'list', kind: 'bullets' }) },
    { id: 'word.numbers', label: 'Numbered list', icon: ListOrdered, on: () => now.list === 'numbers', not: not('list'), does: () => run({ do: 'list', kind: 'numbers' }) },
  ];
  const add: Acts = [
    { id: 'word.link', label: 'Link', icon: Link, not: () => (now.chosen ? not('link')() : 'Choose the words first'), does: () => askLink(run) },
    { id: 'word.unlink', label: 'Remove the link', icon: Unlink, fits: () => now.link, does: () => run({ do: 'link', href: null }) },
    { id: 'word.picture', label: 'Picture', icon: Image, does: () => askPicture(run) },
    { id: 'word.table', label: 'Table', icon: Table, not: not('table'), does: () => run({ do: 'table', rows: 3, columns: 3 }) },
    '-',
    { id: 'word.row', label: 'Row below', icon: Rows3, fits: () => now.inTable, does: () => run({ do: 'row', how: 'add' }) },
    { id: 'word.column', label: 'Column beside', icon: Columns3, fits: () => now.inTable, does: () => run({ do: 'column', how: 'add' }) },
    { id: 'word.no-row', label: 'Remove the row', icon: Trash2, fits: () => now.inTable, does: () => run({ do: 'row', how: 'remove' }) },
    { id: 'word.no-column', label: 'Remove the column', icon: Trash2, fits: () => now.inTable, does: () => run({ do: 'column', how: 'remove' }) },
  ];
  const paragraphs: Acts = styles.map(({ id, name }) => ({ id: `word.style.${id}`, label: nameOf(name), on: () => now.style === id, alone: true, does: () => run({ do: 'style', id }) }));
  const style = styles.find(({ id }) => id === now.style)?.name;
  return (
    // The cursor stays in the text.
    <div className="wd-bar" onMouseDown={(e) => e.preventDefault()}>
      {styles.length > 0 && <ActMenu label={style ? nameOf(style) : 'Style'} icon={Type} about="Style" acts={paragraphs} on={undefined} />}
      <Toolbar label="Formatting" acts={tools} on={undefined} />
      <ActMenu label="Add" icon={Plus} about="Add" acts={add} on={undefined} />
    </div>
  );
}

/** Word calls it `heading 1`, and shows `Heading 1`. */
const nameOf = (name: string) => (name === 'Normal' ? 'Text' : name.slice(0, 1).toUpperCase() + name.slice(1));

function askLink(run: (command: Command) => void) {
  show((close) => (
    <Dialog title="Link" onClose={close}>
      <Form
        fields={[{ id: 'href', name: 'Address', holds: 'text', required: true }]} does="Add" onCancel={close}
        onSave={({ href }) => {
          const typed = String(href).trim();
          const full = /^[a-z][a-z0-9+.-]*:/i.test(typed) ? typed : typed.includes('@') && !typed.includes('/') ? `mailto:${typed}` : `https://${typed}`;
          if (!/^(?:https?|mailto|tel):/i.test(full)) return { href: 'Only web pages, mail and phones' };
          run({ do: 'link', href: full });
          close();
          return undefined;
        }}
      />
    </Dialog>
  ));
}

function askPicture(run: (command: Command) => void) {
  const input = document.createElement('input');
  input.type = 'file';
  input.accept = Object.keys(PICTURES).join(',');
  input.addEventListener('change', () => void (async () => {
    const file = input.files?.[0];
    if (!file) return;
    if (!isPicture(file.type) || file.size > LARGEST) return say('Pictures can be PNG, JPEG or GIF, up to 20 MB');
    const drawn = await createImageBitmap(file).catch(() => null);
    if (!drawn) return say('This picture cannot be read');
    const smaller = Math.min(1, WIDEST / (drawn.width * 0.75));
    run({ do: 'picture', bytes: await file.arrayBuffer(), mime: file.type, wide: drawn.width * 0.75 * smaller, high: drawn.height * 0.75 * smaller, name: file.name });
    drawn.close();
  })());
  input.click();
}
