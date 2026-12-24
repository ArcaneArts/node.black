import { Diamond, Ellipsis, KeyRound, Unplug } from 'lucide-react';
import { ago, NOW } from '../../data/time.ts';
import { type At, useHold } from '../../shared/menu.tsx';
import type { Connection } from './data.ts';
import { Glyph, type Look } from './map.tsx';
import type { Spot } from './reach.ts';
import { byKey } from './side.tsx';

export interface Tile {
  id: string;
  name: string;
  /** One or two words on how much it may do. */
  may: string;
  look: (id: string) => Look;
  of?: Connection;
}

const DAY = 86_400_000;
export const idle = (one: Connection) => !one.cut && NOW - one.last > 30 * DAY;

function when(one: Connection, offline: boolean): string {
  if (one.cut) return 'Cut off';
  const may = one.level === 'read' ? 'Read' : 'Write';
  if (one.now && !offline) return `${may}, working now`;
  return `${may}, ${idle(one) ? `unused since ${ago(one.last)}` : ago(one.last)}`;
}

/** Every way into the account side by side. Whichever is brightest can reach
 * the most. */
export function Tiles({ tiles, map, chosen, menuOn, offline, onChoose, onMenu }: {
  tiles: Tile[];
  map: Spot;
  chosen: string;
  menuOn: string | null;
  offline: boolean;
  onChoose: (id: string) => void;
  onMenu: (of: Connection, at: At) => void;
}) {
  return (
    <div className="usr-tiles" role="group" aria-label="What can act on this account">
      {tiles.map((one) => (
        <OneTile key={one.id} tile={one} map={map} on={one.id === chosen} open={menuOn === one.id} offline={offline} onChoose={() => onChoose(one.id)} onMenu={onMenu} />
      ))}
    </div>
  );
}

function OneTile({ tile, map, on, open, offline, onChoose, onMenu }: {
  tile: Tile;
  map: Spot;
  on: boolean;
  open: boolean;
  offline: boolean;
  onChoose: () => void;
  onMenu: (of: Connection, at: At) => void;
}) {
  const { of } = tile;
  const { ended, ...hold } = useHold((at) => of && onMenu(of, at));
  return (
    <div
      className="usr-tile"
      data-on={on || undefined}
      data-menu={open || undefined}
      data-cut={of?.cut}
      {...hold}
      onKeyDown={byKey(of && ((at) => onMenu(of, at)))}
      onContextMenu={(e) => {
        e.preventDefault();
        e.stopPropagation();
        if (of) onMenu(of, { x: e.clientX, y: e.clientY });
      }}
    >
      <button type="button" className="usr-tile-main" aria-pressed={on} onClick={() => !ended() && onChoose()}>
        <Glyph map={map} look={tile.look} />
        <span className="usr-tile-name">
          {of?.kind === 'key' && <KeyRound size={13} aria-label="Key" />}
          <b title={tile.name.length > 24 ? tile.name : undefined}>{tile.name}</b>
        </span>
        <small className={of && idle(of) ? 'attention' : undefined}>
          {of && idle(of) && <Diamond size={11} aria-hidden />}
          {of?.cut && <Unplug size={12} aria-hidden />}
          {of?.now && !of.cut && !offline && <i className="usr-dot" />}
          <span>{of ? when(of, offline) : tile.may}</span>
        </small>
      </button>
      {of && (
        <button
          type="button"
          className="icon usr-more"
          aria-label={`More for ${tile.name.slice(0, 60)}`}
          onClick={(e) => {
            const spot = e.currentTarget.getBoundingClientRect();
            onMenu(of, { x: spot.left, y: spot.bottom });
          }}
        >
          <Ellipsis size={16} />
        </button>
      )}
    </div>
  );
}
