// The bar above a phone's keyboard. There is no Tab and there are no shortcuts
// there, so whatever the keys cannot do is here.

import { IndentDecrease, IndentIncrease, KeyboardOff, Search } from 'lucide-react';
import { useEffect, useState, useSyncExternalStore } from 'react';
import { createPortal } from 'react-dom';
import { AddButton, LISTS, LOOKS, RichTools, STEPS, StyleButton, type Tool, Tools } from './bar.tsx';
import type { Editor } from './editor.ts';

const DEPTH: Tool[] = [
  { action: 'shallower', label: 'Less indentation', Icon: IndentDecrease, off: (now) => now.list === null && !now.code },
  { action: 'deeper', label: 'More indentation', Icon: IndentIncrease, off: (now) => now.list === null && !now.code },
];
const FIND: Tool[] = [{ action: 'find', label: 'Find', Icon: Search }];
/** Two taps away on most phones. */
const SIGNS = ['{', '}', '(', ')', '[', ']', '<', '>', '/', '=', ';', ':', '"', "'", '`', '_', '-', '+', '*', '&', '|', '!', '#', '$', '\\'];

/** A keyboard is at least this high. Less is the address bar of the browser. */
const LEAST = 120;
const HEIGHT = 50;

/** Where the keyboard begins, or null while there is none. Android makes the page
 * smaller for it, and an iPhone only the part that can be seen. */
function useKeyboard(editor: Editor): number | null {
  const [top, setTop] = useState<number | null>(null);
  useEffect(() => {
    const seen = window.visualViewport;
    if (!seen || !matchMedia('(pointer: coarse)').matches) return;
    /** How high the page is without one, for each width it had. */
    const full = new Map<number, number>();
    const look = () => {
      const width = Math.round(seen.width * seen.scale);
      const height = seen.height * seen.scale;
      full.set(width, Math.max(full.get(width) ?? 0, height));
      const inside = editor.view.dom.contains(document.activeElement);
      const open = inside && (full.get(width) ?? 0) - height > LEAST;
      const at = open ? Math.round(seen.offsetTop + seen.height) : null;
      editor.covered = at === null ? 0 : Math.max(0, innerHeight - at) + HEIGHT;
      setTop(at);
    };
    // The focus moves from a page to a cell in it, and is nowhere in between.
    const soon = () => void setTimeout(look);
    look();
    seen.addEventListener('resize', look);
    seen.addEventListener('scroll', look);
    editor.view.dom.addEventListener('focusin', soon);
    editor.view.dom.addEventListener('focusout', soon);
    return () => {
      seen.removeEventListener('resize', look);
      seen.removeEventListener('scroll', look);
      editor.view.dom.removeEventListener('focusin', soon);
      editor.view.dom.removeEventListener('focusout', soon);
      editor.covered = 0;
    };
  }, [editor]);
  return top;
}

export function KeysBar({ editor }: { editor: Editor }) {
  const now = useSyncExternalStore(editor.watch, editor.now);
  const top = useKeyboard(editor);
  if (top === null || now.locked) return null;
  return createPortal(
    <div className="ed-keys" role="toolbar" aria-label="Above the keyboard" style={{ top: top - HEIGHT, height: HEIGHT }}>
      <div className="ed-bar">
        {now.rich ? <RichTools editor={editor} now={now.rich} /> : editor.isPage ? (
          <>
            <StyleButton editor={editor} now={now} />
            <span><Tools editor={editor} now={now} all={LISTS} /></span>
            <span><Tools editor={editor} now={now} all={DEPTH} /></span>
            <span><Tools editor={editor} now={now} all={LOOKS} /></span>
            <AddButton editor={editor} now={now} />
          </>
        ) : (
          <>
            <span><Tools editor={editor} now={now} all={DEPTH} /></span>
            <span>{SIGNS.map((sign) => <button key={sign} type="button" className="ed-key" onMouseDown={(e) => e.preventDefault()} onClick={() => editor.type(sign)}>{sign}</button>)}</span>
            <Tools editor={editor} now={now} all={FIND} />
          </>
        )}
        <span><Tools editor={editor} now={now} all={STEPS} /></span>
      </div>
      <button type="button" className="ed-keys-away" aria-label="Put the keyboard away" onMouseDown={(e) => e.preventDefault()} onClick={() => editor.blur()}>
        <KeyboardOff size={18} />
      </button>
    </div>,
    document.body,
  );
}
