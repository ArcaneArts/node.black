import { X } from 'lucide-react';
import { useSyncExternalStore } from 'react';

interface Toast {
  id: number;
  text: string;
  undo?: () => void;
}

let toasts: Toast[] = [];
let next = 0;
const listeners = new Set<() => void>();

function set(change: Toast[]) {
  toasts = change;
  for (const tell of listeners) tell();
}

/** Says what just happened, with a way back if there is one. */
export function say(text: string, undo?: () => void) {
  const id = next++;
  set([...toasts, undo ? { id, text, undo } : { id, text }]);
  setTimeout(() => set(toasts.filter((one) => one.id !== id)), undo ? 9000 : 4500);
}

export function Toasts() {
  const now = useSyncExternalStore(
    (tell) => {
      listeners.add(tell);
      return () => listeners.delete(tell);
    },
    () => toasts,
  );
  const close = (id: number) => set(now.filter((one) => one.id !== id));
  return (
    <div className="toasts" role="status">
      {now.map(({ id, text, undo }) => (
        <div key={id} className="toast glass">
          <span>{text}</span>
          {undo && <button type="button" className="quiet strong" onClick={() => { undo(); close(id); }}>Undo</button>}
          <button type="button" className="icon" aria-label="Dismiss" onClick={() => close(id)}><X size={14} /></button>
        </div>
      ))}
    </div>
  );
}
