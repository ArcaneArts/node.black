import { AlignCenter, AlignJustify, AlignLeft, AlignRight, Bold, ChevronDown, Code, Italic, Link, List, ListChecks, ListOrdered, type LucideIcon, Plus, Quote, Redo2, Strikethrough, Underline, Undo2 } from 'lucide-react';
import { useSyncExternalStore } from 'react';
import type { Action, Editor, Now } from './editor.ts';
import { openMenu } from './menu.ts';
import type { Align } from './rich/read.ts';
import type { RichNow } from './rich/rich.ts';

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

const RICH: ['bold' | 'italic' | 'under' | 'strike', string, LucideIcon][] = [['bold', 'Bold', Bold], ['italic', 'Italic', Italic], ['under', 'Underline', Underline], ['strike', 'Strike through', Strikethrough]];
const ALIGNED: [Align, string, LucideIcon][] = [['left', 'Left', AlignLeft], ['center', 'Center', AlignCenter], ['right', 'Right', AlignRight], ['justify', 'Both sides', AlignJustify]];
/** Points, as other programs name them. */
const SIZES = [9, 10, 11, 12, 14, 16, 18, 24, 30, 36, 48];
const COLORS: [string, string | null][] = [['Black', null], ['Gray', '#6e6e73'], ['Red', '#c0392b'], ['Orange', '#c05600'], ['Green', '#1e7d46'], ['Blue', '#1155cc'], ['Purple', '#7a3fb0']];

/** Looks that rich text can hold and Markdown cannot. */
export function RichTools({ editor, now }: { editor: Editor; now: RichNow }) {
  const keep = (e: { preventDefault: () => void }) => e.preventDefault();
  const Aligned = ALIGNED.find(([to]) => to === now.align)?.[2] ?? AlignLeft;
  const size = now.size / 2;
  return (
    <>
      <button
        type="button" className="ed-bar-style ed-bar-size" aria-label={`Size, ${size}`} title="Size" aria-haspopup="menu" onMouseDown={keep}
        onClick={(e) => openMenu(e.currentTarget, 'Size', SIZES.map((one) => ({ label: String(one), run: () => editor.look({ size: one * 2 }) })), () => editor.focus())}
      >
        {size}<ChevronDown size={14} />
      </button>
      <span>
        {RICH.map(([name, label, Icon]) => (
          <button key={name} type="button" aria-label={label} title={label} aria-pressed={now[name]} onMouseDown={keep} onClick={() => editor.look({ [name]: !now[name] })}><Icon size={17} /></button>
        ))}
        <button
          type="button" aria-label="Color" title="Color" aria-haspopup="menu" onMouseDown={keep}
          onClick={(e) => openMenu(e.currentTarget, 'Color', COLORS.map(([label, color]) => ({ label, run: () => editor.look({ color }) })), () => editor.focus())}
        >
          <i className="ed-bar-ink" style={now.color ? { background: now.color } : undefined} />
        </button>
        <button
          type="button" aria-label="Align" title="Align" aria-haspopup="menu" onMouseDown={keep}
          onClick={(e) => openMenu(e.currentTarget, 'Align', ALIGNED.map(([to, label]) => ({ label, run: () => editor.align(to) })), () => editor.focus())}
        >
          <Aligned size={17} />
        </button>
      </span>
    </>
  );
}

/** The common looks, for people who do not know any shortcuts. On a phone it is
 * `KeysBar` that has them. */
export function EditorBar({ editor }: { editor: Editor }) {
  const now = useSyncExternalStore(editor.watch, editor.now);
  if (now.locked) return null;
  if (now.rich) return <div className="ed-bar" role="toolbar" aria-label="Formatting"><RichTools editor={editor} now={now.rich} /><span className="ed-bar-end"><Tools editor={editor} now={now} all={STEPS} /></span></div>;
  // Code has no looks, lists or pictures.
  if (!editor.isPage) return <div className="ed-bar" role="toolbar" aria-label="Formatting"><span className="ed-bar-end"><Tools editor={editor} now={now} all={STEPS} /></span></div>;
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
