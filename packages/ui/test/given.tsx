// What the examples in docs/ may use without declaring it.

export { useState } from 'react';
export { Bold, CalendarDays, KeyRound, Laptop, MessageSquare, Mic, NotebookText, Pencil, Plus, Trash2 } from 'lucide-react';
import { Mail, NotebookText as Note, Trash2 as Trash, Waves } from 'lucide-react';
import { type Acts, acts, type Host, type PathPart, type Place, type Thing } from '../src/index.ts';

export interface File {
  id: string;
  name: string;
  bytes: number;
  open: boolean;
}
export const file: File = { id: 'k29x', name: 'plan.md', bytes: 3900, open: true };
export const files: File[] = [file];
export const drawFile = (one: File): Thing => ({ id: one.id, name: one.name, icon: Note });
export const file_ = acts<File>()('file', {
  open: { label: 'Open', does: () => {} },
  trash: { label: 'Move to trash', icon: Trash, keys: 'Backspace', does: () => {} },
});
export const fileActs: Acts<File> = [file_.open, '-', file_.trash];
export const path: PathPart[] = [{ id: 'root', name: 'Tidewater', to: '/' }, { id: 'k29x', name: 'plan.md', to: '/plan.md' }];
export const home: Place = { id: 'tree', name: 'Tidewater', to: '/', icon: Waves };
export const mail: Place = { id: 'mail', name: 'Mail', to: '/apps/mail', icon: Mail, count: 4 };
export const host: Host = { go: () => {}, href: (to) => to, person: (id) => ({ id, name: id, is: 'person' }), me: 'sam', now: () => 0, device: 'this Mac' };
