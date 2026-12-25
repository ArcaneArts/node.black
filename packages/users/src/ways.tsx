import type { Connection } from '@node-black/client';
import { ActMenu, type Acts, Canvas, openMenu, Status, useWords } from '@node-black/ui';
import { KeyRound, Unplug } from 'lucide-react';
import './users.css';
import { Glyph, type Lit } from './map.tsx';
import type { Spot } from './reach.ts';

export interface Way {
  id: string;
  name: string;
  look: (id: string) => Lit;
  /** Missing for the avatar itself. */
  of?: Connection;
}

const MONTH = 30 * 86_400_000;
const NOW = 2 * 60_000;
export const isIdle = (one: Connection, now: number): boolean => one.on && now - (one.used ?? one.made) > MONTH;

/** Everything that works as an avatar side by side. Whichever is brightest can reach
 * the most. */
export function Ways({ ways, map, chosen, now, acts, onChoose }: { ways: readonly Way[]; map: Spot; chosen: string; now: number; acts: Acts<Connection>; onChoose: (id: string) => void }) {
  const { ago } = useWords();
  const said = ({ of }: Way) => {
    if (!of) return { tone: 'quiet' as const, text: 'Their own access' };
    if (!of.on) return { tone: 'quiet' as const, text: 'Cut off' };
    const may = of.kind === 'mcp' ? 'Everything' : of.limits.level === 'read' ? 'Read' : of.limits.level === 'write' ? 'Write' : 'Admin';
    if (isIdle(of, now)) return { tone: 'attention' as const, text: `${may}, ${of.used ? `unused since ${ago(of.used)}` : 'never used'}` };
    return of.used && now - of.used < NOW ? { tone: 'moving' as const, text: `${may}, working now` } : { tone: 'quiet' as const, text: `${may}, ${of.used ? ago(of.used) : 'not used yet'}` };
  };
  return (
    <Canvas reason="Small maps side by side, to compare how much each can reach" label="What works as this avatar">
      <div className="usr-ways">
        {ways.map((one) => {
          const { of } = one;
          return (
            <div key={one.id} className="usr-way" data-on={one.id === chosen || undefined} data-cut={(of && !of.on) || undefined} onContextMenu={(e) => { if (!of) return; e.preventDefault(); e.stopPropagation(); openMenu({ at: { x: e.clientX, y: e.clientY }, about: of.name, acts, on: of }); }}>
              <button type="button" className="usr-way-main" aria-pressed={one.id === chosen} onClick={() => onChoose(one.id)}>
                <Glyph map={map} look={one.look} />
                <span className="usr-way-name">{of?.kind === 'key' && <KeyRound size={13} aria-label="Key" />}{of && !of.on && <Unplug size={13} aria-hidden />}<b title={one.name}>{one.name}</b></span>
                <Status live={said(one)} />
              </button>
              {of && <ActMenu acts={acts} on={of} about={of.name} />}
            </div>
          );
        })}
      </div>
    </Canvas>
  );
}
