import { isValidElement, type ReactElement, type ReactNode } from 'react';
import './look.css';
import { useHost } from './host.tsx';
import { FaceAt, LeadMark, type Lead, Status, SyncMark, useSyncWords, People } from './marks.tsx';
import { Switch } from './choose.tsx';
import type { Live, Sync, Tone } from './types.ts';
import { grows, growsPicture } from './travel.ts';

/** What a thing looks like, small enough for a panel. `Summary` draws it. */
export type LookAt =
  /** A picture, by its address or drawn. */
  | { as: 'picture'; picture: ReactNode }
  /** Up to twelve pictures of what is inside. */
  | { as: 'pictures'; pictures: readonly ReactNode[] }
  /** The beginning of a text. */
  | { as: 'page'; page: ReactNode }
  | { as: 'code'; text: string }
  | { as: 'person'; who: string }
  /** The latest things inside something that is not a folder. */
  | { as: 'inside'; inside: readonly { name: string; note: string; tone?: Tone }[] }
  /** `Largest`, or another chart. */
  | { as: 'chart'; chart: ReactNode }
  | { as: 'nothing' };

export function Look({ of, lead }: { of: LookAt; lead?: Lead }) {
  switch (of.as) {
    case 'picture':
      return <div className="nb-look" data-as="picture">{typeof of.picture === 'string' ? <img src={of.picture} alt="" /> : of.picture}</div>;
    case 'pictures':
      return <div className="nb-look" data-as="pictures" data-few={of.pictures.length < 12 || undefined}>{of.pictures.slice(0, of.pictures.length < 12 ? 4 : 12).map((one, i) => <span key={i}>{typeof one === 'string' ? <img src={one} alt="" loading="lazy" /> : one}</span>)}</div>;
    case 'page':
      return <div className="nb-look" data-as="page">{of.page}</div>;
    case 'code':
      return <div className="nb-look" data-as="page"><pre>{of.text.split('\n').slice(0, 16).join('\n')}</pre></div>;
    case 'person':
      return <div className="nb-look" data-as="mark"><FaceAt who={of.who} px={96} /></div>;
    case 'inside':
      return <div className="nb-look" data-as="inside">{of.inside.map((one) => <p key={one.name}><b>{one.name}</b><small data-tone={one.tone}>{one.note}</small></p>)}</div>;
    case 'chart':
      return <div className="nb-look" data-as="chart">{of.chart}</div>;
    case 'nothing':
      return <div className="nb-look" data-as="mark">{lead && <LeadMark lead={lead} size={44} />}</div>;
    default: {
      const never: never = of;
      return never;
    }
  }
}

/** One thing, for the panel beside a list. Every kind has the same parts in the
 * same order, so the eye learns it once. */
export function Summary({ name, note, look, lead, live, acts, children, path }: {
  name: string;
  /** `Picture, 8.4 MB` */
  note: string;
  /** What it looks like, or a component that draws a `Look` by itself. */
  look: LookAt | ReactElement;
  lead?: Lead;
  live?: Live | undefined;
  /** `<Act main do={open} …/>` and one more. */
  acts?: ReactNode;
  /** `Keep`, `People`, `Feed`, `Facts`: whatever it has. */
  children?: ReactNode;
  path?: string;
}) {
  return (
    <>
      {isValidElement(look) ? look : <Look of={look as LookAt} {...(lead && { lead })} />}
      <div className="nb-summary">
        <h2>{name}</h2>
        <p>{note}</p>
      </div>
      {live && <Status live={live} wraps />}
      {acts && <div className="nb-summary-acts">{acts}</div>}
      {children}
      {path && <p className="nb-summary-path">{path}</p>}
    </>
  );
}

/** Where a thing is, and the switch that keeps it on this device. */
export function Keep({ sync, onKeep, not }: { sync: Sync; onKeep: (always: boolean) => void; not?: string }) {
  const { long } = useSyncWords();
  return <Switch name="Always sync" on={sync === 'always'} onSwitch={onKeep} not={not} note={<><SyncMark sync={sync} /><span>{long(sync)}</span></>} />;
}

/** The top of a page about one thing or person: its face or icon, its name, and
 * what matters about it. */
export function Heading({ lead, name, children, grow }: {
  lead?: Lead;
  name: string;
  /** One or two quiet lines. */
  children?: ReactNode;
  /** Its ID, so it grows out of the row it was opened from. */
  grow?: string;
}) {
  const { person } = useHost();
  return (
    <header className="nb-heading">
      {lead && (lead.face ? <FaceAt who={lead.face} px={56} /> : <span className="nb-heading-lead" style={grow ? growsPicture(grow) : undefined}><LeadMark lead={lead} size={26} /></span>)}
      <div>
        <h2 style={grow ? grows(grow) : undefined}>{name || (lead?.face && person(lead.face).name)}</h2>
        {children && <div>{children}</div>}
      </div>
    </header>
  );
}

export { People };
