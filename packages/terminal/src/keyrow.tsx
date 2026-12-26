// The keys that a phone has not, in a row above its keyboard.

import { ArrowDown, ArrowLeft, ArrowRight, ArrowUp, ClipboardPaste, Keyboard } from 'lucide-react';
import { type PointerEvent, type ReactNode, useEffect, useRef } from 'react';
import { after, type Holding, NOTHING_HELD, pressed, type Special } from './keys.ts';
import './keyrow.css';

export { after, type Holding, NOTHING_HELD, type Special };

const SIGNS = ['|', '/', '~', '-', '_', '$', '*', '&', '"', "'", '`', '<', '>', '=', ':', ';', '\\', '{', '}', '[', ']', '(', ')', '#', '!'];
/** How long before a key that is held down comes again, and how often. */
const [WAIT, EVERY] = [420, 60];

/** A key that comes again while it is held, and never takes the keyboard away. */
function Key({ label, held, repeats = false, onPress, children }: { label: string; held?: 'no' | 'once' | 'on'; repeats?: boolean; onPress: () => void; children: ReactNode }) {
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const press = useRef(onPress);
  press.current = onPress;
  const up = () => clearTimeout(timer.current);
  useEffect(() => up, []);
  const down = (e: PointerEvent) => {
    if (!repeats || !e.isPrimary) return;
    press.current();
    const again = () => { press.current(); timer.current = setTimeout(again, EVERY); };
    timer.current = setTimeout(again, WAIT);
  };
  return (
    <button
      type="button" className="tm-key" aria-label={label} data-held={held === 'no' ? undefined : held} aria-pressed={held && held !== 'no'}
      // Without this, the keyboard would go away.
      onMouseDown={(e) => e.preventDefault()}
      onPointerDown={down} onPointerUp={up} onPointerCancel={up} onPointerLeave={up}
      onClick={(e) => { if (!repeats || e.detail === 0) onPress(); }}
      onContextMenu={(e) => e.preventDefault()}
    >
      {children}
    </button>
  );
}

export function KeyRow({ holding, onHold, onKey, onType, onPaste, onKeyboard }: {
  holding: Holding;
  onHold: (to: Holding) => void;
  onKey: (key: Special) => void;
  onType: (text: string) => void;
  onPaste: () => void;
  onKeyboard: () => void;
}) {
  return (
    <div className="tm-keys" role="toolbar" aria-label="Keys">
      <div className="tm-keys-in">
        <Key label="Escape" onPress={() => onKey('Escape')}>esc</Key>
        <Key label="Tab" onPress={() => onKey('Tab')}>tab</Key>
        <Key label="Control" held={holding.ctrl} onPress={() => onHold({ ...holding, ctrl: pressed(holding.ctrl) })}>ctrl</Key>
        <Key label="Alt" held={holding.alt} onPress={() => onHold({ ...holding, alt: pressed(holding.alt) })}>alt</Key>
        <Key label="Left" repeats onPress={() => onKey('Left')}><ArrowLeft size={17} /></Key>
        <Key label="Up" repeats onPress={() => onKey('Up')}><ArrowUp size={17} /></Key>
        <Key label="Down" repeats onPress={() => onKey('Down')}><ArrowDown size={17} /></Key>
        <Key label="Right" repeats onPress={() => onKey('Right')}><ArrowRight size={17} /></Key>
        <Key label="Paste" onPress={onPaste}><ClipboardPaste size={17} /></Key>
        {SIGNS.map((sign) => <Key key={sign} label={sign} onPress={() => onType(sign)}>{sign}</Key>)}
        <Key label="Page up" repeats onPress={() => onKey('PageUp')}>pg up</Key>
        <Key label="Page down" repeats onPress={() => onKey('PageDown')}>pg dn</Key>
        <Key label="Home" onPress={() => onKey('Home')}>home</Key>
        <Key label="End" onPress={() => onKey('End')}>end</Key>
        <Key label="Delete" repeats onPress={() => onKey('Delete')}>del</Key>
      </div>
      <Key label="Show or hide the keyboard" onPress={onKeyboard}><Keyboard size={18} /></Key>
    </div>
  );
}
