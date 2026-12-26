// Small marks that mean the same thing everywhere: who, where, and what is
// happening.

import { CircleAlert, Diamond, File } from 'lucide-react';
import { type CSSProperties, type ReactNode, useState } from 'react';
import './marks.css';
import { keyOf, useHost, useWho, useWords } from './host.tsx';
import { drawnAs, type Shade, tintColor } from './colors.ts';
import type { Icon, Live, Sync, Tint, Who } from './types.ts';
import { listed } from './words.ts';

const FACE = { small: 20, normal: 26, large: 56, huge: 96 } as const;
export type FaceSize = keyof typeof FACE;

/** Whether a picture could not be loaded, such as a damaged photo, and what its
 * `img` has to call then. */
export function useBroken(src: unknown): [broken: boolean, onError: () => void] {
  const [broken, setBroken] = useState<unknown>(null);
  return [typeof src === 'string' && broken === src, () => setBroken(src)];
}

/** A picture by its address, for other components, or what stands in for it if
 * it cannot be loaded. */
export function Shot({ src, instead }: { src: string; instead: ReactNode }) {
  const [broken, onError] = useBroken(src);
  return broken ? instead : <img src={src} alt="" draggable={false} loading="lazy" onError={onError} />;
}

/** Draws a face at an exact size, for other components. */
export function FaceAt({ who, px, here = false }: { who: Who; px: number; here?: boolean }) {
  const { name, is, picture, address } = useWho()(who);
  const style: CSSProperties = { width: px, height: px, fontSize: px * 0.42 };
  const letter = [...name][0]?.toUpperCase();
  return (
    <span className="nb-face" data-is={is} data-here={here || undefined} style={style} title={here ? `${name}, here now` : address && address !== name ? `${name}, ${address}` : name}>
      {picture ? <Shot src={picture} instead={letter} /> : letter}
    </span>
  );
}

/** One avatar, whoever is behind it. Somebody without one here is an empty ring. */
export function Face({ who, size = 'normal', here = false }: {
  who: Who;
  size?: FaceSize;
  /** They are looking at this right now. */
  here?: boolean;
}) {
  return <FaceAt who={who} px={FACE[size]} here={here} />;
}

/** Several faces that overlap. The first four, then a number. */
export function Faces({ who, here = [], size = 'normal' }: { who: readonly Who[]; here?: readonly string[]; size?: 'small' | 'normal' }) {
  return (
    <span className="nb-faces">
      {who.slice(0, 4).map((one) => <FaceAt key={keyOf(one)} who={one} px={FACE[size]} here={typeof one === 'string' && here.includes(one)} />)}
      {who.length > 4 && <span className="nb-faces-more">+{who.length - 4}</span>}
    </span>
  );
}

/** Everyone who has something, by face and name. Pressing it opens the place
 * where that is changed. */
export function People({ who, here = [], none = 'Only you', onPress }: { who: readonly Who[]; here?: readonly string[]; none?: string; onPress?: () => void }) {
  const person = useWho();
  const inner = (
    <>
      <Faces who={who} here={here} />
      <span>{who.length > 0 ? listed(who.map((one) => person(one).name)) : none}</span>
    </>
  );
  return onPress ? <button type="button" className="nb-people" onClick={onPress}>{inner}</button> : <div className="nb-people">{inner}</div>;
}

export function useSyncWords(): { short: (sync: Sync) => string; long: (sync: Sync) => string } {
  const { device } = useHost();
  return {
    short: (sync) => ({ online: 'Online', here: `On ${device}`, always: 'Always synced' })[sync],
    long: (sync) => ({
      online: 'Online. Opening it needs a connection.',
      here: `On ${device}, because you used it. It may be cleared to make room.`,
      always: `Kept on ${device}, and works without a connection.`,
    })[sync],
  };
}

/** Where a thing is. A ring that fills up: empty, half, full. While something
 * is moving, the ring is the progress. */
export function SyncMark({ sync, progress }: { sync: Sync; progress?: number | undefined }) {
  const { short } = useSyncWords();
  if (progress !== undefined) {
    const round = 2 * Math.PI * 5;
    return (
      <svg className="nb-sync" data-moving viewBox="0 0 14 14" role="img" aria-label={`Moving, ${Math.round(progress * 100)}%`}>
        <circle cx="7" cy="7" r="5" className="nb-sync-track" />
        <circle cx="7" cy="7" r="5" className="nb-sync-done" strokeDasharray={`${round * progress} ${round}`} transform="rotate(-90 7 7)" />
      </svg>
    );
  }
  return (
    <svg className="nb-sync" data-sync={sync} viewBox="0 0 14 14" role="img" aria-label={short(sync)}>
      <circle cx="7" cy="7" r="5" className="nb-sync-ring" />
      {sync === 'here' && <path d="M2 7a5 5 0 0 0 10 0Z" className="nb-sync-fill" />}
      {sync === 'always' && <circle cx="7" cy="7" r="5" className="nb-sync-fill" />}
    </svg>
  );
}

/** What is happening, in words, with a shape as well as a color. */
export function Status({ live, wraps = false }: {
  live: Live;
  /** Takes more than one line instead of being cut off. */
  wraps?: boolean;
}) {
  return (
    <span className="nb-status" data-tone={live.tone} data-wraps={wraps || undefined}>
      {live.tone === 'trouble' && <CircleAlert size={14} aria-hidden />}
      {live.tone === 'attention' && <Diamond size={12} aria-hidden />}
      {live.tone === 'moving' && (live.progress === undefined ? <i className="nb-dot" aria-hidden /> : <SyncMark sync="online" progress={live.progress} />)}
      <span>{live.from ? `${live.from}: ${live.text}` : live.text}</span>
    </span>
  );
}

/** A word or two that sorts a thing, such as a label or a state. */
export function Tag({ children, tint, icon: Shape, onRemove }: { children: string; tint?: Tint | Shade | undefined; icon?: Icon | undefined; onRemove?: () => void }) {
  return (
    <span className="nb-tag" data-tint={typeof tint === 'object' ? '' : tint} style={tint && { '--tint': tintColor(tint) }}>
      {Shape ? <Shape size={12} aria-hidden /> : tint && <i aria-hidden />}
      <span>{children}</span>
      {onRemove && <button type="button" aria-label={`Remove ${children}`} onClick={onRemove}>×</button>}
    </span>
  );
}

/** Where something is in a text: the first letter, and the one after the last. */
export type Marks = readonly (readonly [from: number, to: number])[];

/** A text with some of its words marked, such as the ones somebody looked for. */
export function Marked({ text, marks = [] }: { text: string; marks?: Marks | undefined }) {
  const out: ReactNode[] = [];
  let at = 0;
  for (const [from, to] of marks) {
    if (from < at || to <= from) continue;
    out.push(text.slice(at, from), <mark key={from} className="nb-found-word">{text.slice(from, to)}</mark>);
    at = to;
  }
  return <>{out}{text.slice(at)}</>;
}

/** How many are waiting. Nothing at all when there are none. */
export function Count({ of, loud = false }: {
  of: number;
  /** Someone means you: a mention, or a message to you alone. */
  loud?: boolean;
}) {
  if (of <= 0) return null;
  return <span className="nb-count" data-loud={loud || undefined}>{of > 999 ? '999+' : of}</span>;
}

/** A moment, said the short way, with the exact one on hover. */
export function Ago({ at }: { at: number }) {
  const { ago, weekday, clock } = useWords();
  return <time className="nb-ago" dateTime={new Date(at).toISOString()} title={`${weekday(at)}, ${clock(at)}`}>{ago(at)}</time>;
}

/** What stands in front of a name: a face, a picture, or the icon of its kind. */
export interface Lead {
  /** The ID of an avatar, or `{ name, address }` for somebody without one. */
  face?: Who | undefined;
  icon?: Icon | undefined;
  /** The address of a small picture, or a drawing. */
  picture?: ReactNode;
  tint?: Tint | Shade | undefined;
  /** A folder, which is drawn filled if there is something in it. */
  folder?: 'filled' | 'empty' | undefined;
  /** The color that somebody gave it. */
  shade?: Shade | undefined;
  /** The emoji that somebody gave it, or the address of the picture. On a folder it is
   * on the front, and with anything else it stands in place of the icon. */
  sign?: { emoji: string } | { picture: string } | undefined;
}

/** What `--shade` is for a thing of this color, for its style. */
export const shadeStyle = (shade: Shade): CSSProperties => {
  const { plain, strong } = drawnAs(shade);
  return { '--shade-plain': plain, '--shade-strong': strong } as CSSProperties;
};

/** The mark of something whose picture cannot be shown. */
export const bare = ({ picture: _, ...lead }: Lead): Lead => ({ ...lead, icon: lead.icon ?? File });

const FRONT = 'M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z';

/** An emoji or a picture in place of an icon. */
function Sign({ of, px, instead }: { of: NonNullable<Lead['sign']>; px: number; instead: ReactNode }) {
  if ('emoji' in of) return <span className="nb-thumb" data-emoji style={{ width: px, height: px, fontSize: px * 0.82 }}>{of.emoji}</span>;
  return <span className="nb-thumb" style={{ width: px, height: px }}><Shot src={of.picture} instead={instead} /></span>;
}

/** A folder: full if there is something in it, and only its outline if not. All of it is
 * one drawing, so whatever has room for an icon has room for it. */
function FolderMark({ lead: { folder, shade, sign }, size }: { lead: Lead; size: number }) {
  const picture = sign && 'picture' in sign ? sign.picture : undefined;
  const [broken, onError] = useBroken(picture);
  // Below this there is no room in the front for anything that can be told apart. Then
  // it is larger, and sticks out at the corner.
  const [side, x, y] = size < 24 ? [16, 13, 11.5] : [13, 5.5, 7];
  return (
    <svg className="nb-lead nb-folder" data-folder={folder} data-shade={shade ? '' : undefined} viewBox="0 0 24 24" width={size} height={size} strokeWidth={1.6} strokeLinecap="round" strokeLinejoin="round" style={shade && { ...shadeStyle(shade), color: 'var(--own)' }} aria-hidden>
      <path d={FRONT} />
      {sign && 'emoji' in sign && <text x={x + side / 2} y={y + side * 0.79} fontSize={side * 0.84} textAnchor="middle">{sign.emoji}</text>}
      {picture && !broken && (
        <>
          {size < 24 && <rect x={x - 1.6} y={y - 1.6} width={side + 3.2} height={side + 3.2} rx={5.4} />}
          <image href={picture} x={x} y={y} width={side} height={side} preserveAspectRatio="xMidYMid slice" onError={onError} />
        </>
      )}
    </svg>
  );
}

export function LeadMark({ lead, size = 18 }: { lead: Lead; size?: number }) {
  if (lead.folder) return <FolderMark lead={lead} size={size} />;
  if (lead.sign) return <Sign of={lead.sign} px={size + 4} instead={<LeadMark lead={{ ...lead, sign: undefined }} size={size} />} />;
  if (lead.face) return <FaceAt who={lead.face} px={size + 4} />;
  if (lead.picture) {
    return (
      <span className="nb-thumb" data-shade={lead.shade ? '' : undefined} style={{ width: size + 4, height: size + 4, ...(lead.shade && shadeStyle(lead.shade)) }}>
        {typeof lead.picture === 'string' ? <Shot src={lead.picture} instead={<LeadMark lead={bare(lead)} size={size} />} /> : lead.picture}
      </span>
    );
  }
  const Shape = lead.icon;
  if (Shape) return <Shape className="nb-lead" data-shade={lead.shade ? '' : undefined} size={size} strokeWidth={1.6} aria-hidden style={lead.shade ? { ...shadeStyle(lead.shade), color: 'var(--own)' } : lead.tint && { color: tintColor(lead.tint) }} />;
  return lead.tint ? <i className="nb-swatch" style={{ background: tintColor(lead.tint) }} aria-hidden /> : null;
}
