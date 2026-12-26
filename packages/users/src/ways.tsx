import type { Connection } from '@node-black/client';
import { ActMenu, type Acts, Canvas, openMenu, Status, useWords } from '@node-black/ui';
import { KeyRound, Unplug } from 'lucide-react';
import './users.css';

export interface Way {
  id: string;
  name: string;
  /** Which folders, in words. */
  can: string;
  of: Connection;
}

const MONTH = 30 * 86_400_000;
const NOW = 2 * 60_000;
export const isIdle = (one: Connection, now: number): boolean => one.on && now - (one.used ?? one.made) > MONTH;

/** Everything that works as an avatar side by side, with what each may do and where. */
export function Ways({ ways, chosen, now, acts, onChoose }: { ways: readonly Way[]; chosen: string; now: number; acts: Acts<Connection>; onChoose: (id: string) => void }) {
  const { ago } = useWords();
  const said = ({ of }: Way) => {
    if (!of.on) return { tone: 'quiet' as const, text: 'Cut off' };
    // An AI has all of it, and that is said above.
    const may = (when: string) => (of.kind === 'mcp' ? when.replace(/^./, (first) => first.toUpperCase()) : `${of.limits.level === 'read' ? 'Read' : of.limits.level === 'write' ? 'Write' : 'Admin'}, ${when}`);
    if (isIdle(of, now)) return { tone: 'attention' as const, text: may(of.used ? `unused since ${ago(of.used)}` : 'never used') };
    return of.used && now - of.used < NOW ? { tone: 'moving' as const, text: may('working now') } : { tone: 'quiet' as const, text: may(of.used ? ago(of.used) : 'not used yet') };
  };
  return (
    <Canvas reason="Tiles side by side, to choose the one to look at" label="What works as this avatar">
      <div className="usr-ways">
        {ways.map((one) => {
          const { of } = one;
          return (
            <div key={one.id} className="usr-way" data-on={one.id === chosen || undefined} data-cut={!of.on || undefined} onContextMenu={(e) => { e.preventDefault(); e.stopPropagation(); openMenu({ at: { x: e.clientX, y: e.clientY }, about: of.name, acts, on: of }); }}>
              <button type="button" className="usr-way-main" aria-pressed={one.id === chosen} onClick={() => onChoose(one.id)}>
                <span className="usr-way-name">{of.kind === 'key' && <KeyRound size={13} aria-label="Key" />}{!of.on && <Unplug size={13} aria-hidden />}<b title={one.name}>{one.name}</b></span>
                <small>{one.can}</small>
                <Status live={said(one)} />
              </button>
              <ActMenu acts={acts} on={of} about={of.name} />
            </div>
          );
        })}
      </div>
    </Canvas>
  );
}
