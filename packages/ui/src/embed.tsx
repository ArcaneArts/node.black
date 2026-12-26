// Something that lives elsewhere, shown in the middle of a text as it is right
// now: a view of a table, the coming days of a calendar, a page of a PDF.

import { CloudOff, Lock } from 'lucide-react';
import { type ReactNode, useEffect, useRef } from 'react';
import './embed.css';
import { useHost, useWrittenLink } from './host.tsx';
import { type Lead, LeadMark, Status, useBroken } from './marks.tsx';
import type { Live } from './types.ts';

/** The frame around it. Its name leads to the thing itself, and what is inside
 * works right there. Something long scrolls in its own frame, so the text around
 * it stays where it is. */
export function Embed({ name, note, to, live, lead, end, inline = false, children }: {
  name: string;
  /** Which part of it: `Board`, `page 3 of 12`, `lines 10 to 24`. */
  note?: string | undefined;
  /** Where it opens. */
  to: string;
  live?: Live | undefined;
  lead?: Lead;
  /** One or two quiet actions, such as going to the next page. */
  end?: ReactNode;
  /** In the middle of a line, as large as its words. */
  inline?: boolean;
  /** Nothing, for a kind that has no more to show than its name. */
  children?: ReactNode;
}) {
  const link = useWrittenLink();
  return (
    <section className="nb-embed" data-inline={inline || undefined} aria-label={note ? `${name}, ${note}` : name}>
      <header>
        <a {...link(to)}>{lead && <LeadMark lead={lead} size={16} />}<b>{name}</b></a>
        {note && <small>{note}</small>}
        {live && <Status live={live} />}
        {/* Pressing beside the name takes hold of all of it, in a text that can be changed. */}
        <i data-embed-name="" />
        {end && <span>{end}</span>}
      </header>
      {children !== undefined && children !== null && <div className="nb-embed-in" data-scroll>{children}</div>}
    </section>
  );
}

/** A picture, with nothing around it. Pressing it twice opens it, because one
 * press takes hold of it in a text that can be changed. */
export function EmbedPicture({ src, name, to, instead }: {
  src: string;
  name: string;
  to: string;
  /** If it cannot be drawn, such as a photo in a format of a phone. */
  instead: ReactNode;
}) {
  const [broken, onError] = useBroken(src);
  const { go } = useHost();
  if (broken) return instead;
  return <img className="nb-embed-picture" src={src} alt={name} draggable={false} data-embed-name="" onError={onError} onDoubleClick={() => go(to)} />;
}

const WHY = {
  /** Whoever cannot open it is not told what it is, nor whether it is there. */
  closed: ['You cannot see this', 'You have no access to it, or it was removed.'],
  away: ['This is not here yet', 'It shows when you are back online.'],
  broken: ['This does not work right now', 'Everything else on this page does.'],
} as const;

/** What stands there when the thing itself does not. */
export function EmbedEmpty({ why, onNear }: {
  why: 'waiting' | keyof typeof WHY;
  /** Called once it comes near the screen, with its width. Before that there is
   * no reason to ask for anything. */
  onNear?: (width: number) => void;
}) {
  const box = useRef<HTMLDivElement>(null);
  const near = useRef(onNear);
  near.current = onNear;
  useEffect(() => {
    if (!box.current || !near.current) return;
    const watch = new IntersectionObserver((all) => {
      const last = all.at(-1);
      if (!last?.isIntersecting) return;
      watch.disconnect();
      near.current?.(last.boundingClientRect.width);
    }, { rootMargin: '600px 0px' });
    watch.observe(box.current);
    return () => watch.disconnect();
  }, []);
  if (why === 'waiting') return <div ref={box} className="nb-embed" data-embed-name="" data-why={why} role="status" aria-label="Loading"><i /></div>;
  const [title, note] = WHY[why];
  const Shape = why === 'away' ? CloudOff : Lock;
  return <div ref={box} className="nb-embed" data-embed-name="" data-why={why}>{why !== 'broken' && <Shape size={16} strokeWidth={1.6} aria-hidden />}<p><b>{title}</b><small>{note}</small></p></div>;
}
