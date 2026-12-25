import { Bold, ChevronDown, Code, Italic, Link, List, ListChecks, ListOrdered, type LucideIcon, Plus, Quote, Redo2, Strikethrough, Undo2 } from 'lucide-react';
import { useSyncExternalStore } from 'react';
import type { Action, Editor, Now } from './editor.ts';
import { openMenu } from './menu.ts';

export interface Tool {
  action: Action;
  label: string;
  Icon: LucideIcon;
  on?: (now: Now) => boolean;
  off?: (now: Now) => boolean;
}

export const LOOKS: Tool[] = [
  { action: 'bold', label: 'Bold', Icon: Bold, on: (now) => now.looks.has('strong') },
  { action: 'italic', label: 'Italic', Icon: Italic, on: (now) => now.looks.has('em') },
  { action: 'strike', label: 'Strike through', Icon: Strikethrough, on: (now) => now.looks.has('strike') },
  { action: 'code', label: 'Code', Icon: Code, on: (now) => now.looks.has('code') },
  { action: 'link', label: 'Link', Icon: Link, on: (now) => now.looks.has('link') },
];
export const LISTS: Tool[] = [
  { action: 'bullets', label: 'List', Icon: List, on: (now) => now.list === 'bullet', off: (now) => now.cell },
  { action: 'numbers', label: 'Numbered list', Icon: ListOrdered, on: (now) => now.list === 'number', off: (now) => now.cell },
  { action: 'tasks', label: 'Checklist', Icon: ListChecks, on: (now) => now.list === 'task', off: (now) => now.cell },
  { action: 'quote', label: 'Quote', Icon: Quote, on: (now) => now.quote, off: (now) => now.cell },
];
export const STEPS: Tool[] = [
  { action: 'undo', label: 'Undo', Icon: Undo2, off: (now) => !now.undo },
  { action: 'redo', label: 'Redo', Icon: Redo2, off: (now) => !now.redo },
];
const STYLES: [Action, string, number][] = [['text', 'Text', 0], ['title', 'Title', 1], ['heading', 'Heading', 2], ['subheading', 'Small heading', 3]];

/** Buttons that do something and leave the cursor where it is. */
export function Tools({ editor, now, all }: { editor: Editor; now: Now; all: readonly Tool[] }) {
  return all.map(({ action, label, Icon, on, off }) => (
    <button key={action} type="button" aria-label={label} title={label} aria-pressed={on?.(now)} disabled={off?.(now) ?? false} onMouseDown={(e) => e.preventDefault()} onClick={() => editor.do(action)}>
      <Icon size={17} />
    </button>
  ));
}

/** What kind of paragraph it is. */
export function StyleButton({ editor, now }: { editor: Editor; now: Now }) {
  const style = STYLES.find(([, , level]) => level === now.heading)?.[1] ?? 'Heading';
  return (
    <button
      type="button"
      className="ed-bar-style"
      aria-haspopup="menu"
      disabled={now.cell}
      onMouseDown={(e) => e.preventDefault()}
      onClick={(e) => openMenu(e.currentTarget, 'Style', STYLES.map(([action, label]) => ({ label, run: () => editor.do(action) })), () => editor.focus())}
    >
      {now.code ? 'Code' : style}<ChevronDown size={14} />
    </button>
  );
}

export function AddButton({ editor, now }: { editor: Editor; now: Now }) {
  return (
    <button
      type="button"
      aria-label="Put something in"
      title="Put something in"
      aria-haspopup="menu"
      disabled={now.cell}
      onMouseDown={(e) => e.preventDefault()}
      onClick={(e) => openMenu(e.currentTarget, 'Put something in', [
        { label: 'Table', run: () => editor.do('table') },
        { label: 'Picture', run: () => editor.do('picture'), off: !editor.canAdd },
        { label: 'Code', run: () => editor.do('codeBlock') },
        { label: 'Line', run: () => editor.do('rule') },
      ], () => undefined)}
    >
      <Plus size={18} />
    </button>
  );
}

/** The common looks, for people who do not know any shortcuts. On a phone it is
 * `KeysBar` that has them. */
export function EditorBar({ editor }: { editor: Editor }) {
  const now = useSyncExternalStore(editor.watch, editor.now);
  if (now.locked) return null;
  return (
    <div className="ed-bar" role="toolbar" aria-label="Formatting">
      <StyleButton editor={editor} now={now} />
      <span><Tools editor={editor} now={now} all={LOOKS} /></span>
      <span><Tools editor={editor} now={now} all={LISTS} /></span>
      <AddButton editor={editor} now={now} />
      <span className="ed-bar-end"><Tools editor={editor} now={now} all={STEPS} /></span>
    </div>
  );
}
