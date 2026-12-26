import { tintColor } from '@node-black/ui';
import { Check, Circle, Lock, Repeat2 } from 'lucide-react';
import { memo } from 'react';
import { DAY } from '../days.ts';
import type { Placed } from '../events.ts';

const time = (at: number, hour12: boolean): string => {
  const minutes = Math.round((at % DAY) / 60_000);
  const [hour, minute] = [Math.floor(minutes / 60), minutes % 60];
  const two = String(minute).padStart(2, '0');
  if (!hour12) return `${hour}:${two}`;
  return `${hour % 12 || 12}${minute === 0 ? '' : `:${two}`} ${hour < 12 ? 'am' : 'pm'}`;
};
export const timeOf = time;

/** What to call it for somebody who cannot see where it stands. */
export function spoken(one: Placed, hour12: boolean): string {
  const day = (at: number) => new Date(at).toLocaleDateString('en-GB', { weekday: 'long', day: 'numeric', month: 'long', timeZone: 'UTC' });
  const last = one.days ? one.to - DAY : one.to;
  const when = one.days
    ? day(one.from) + (last > one.from ? ` to ${day(last)}` : '')
    : `${day(one.from)}, ${time(one.from, hour12)} to ${time(one.to, hour12)}`;
  const more = [one.seen.place, one.calendar.name, one.seen.status === 'cancelled' ? 'cancelled' : '', one.seen.invited && !one.seen.answer ? 'not answered yet' : ''];
  return [one.title, when, ...more].filter(Boolean).join(', ');
}

export interface Look {
  chosen: boolean;
  /** It is being held somewhere else, and this is where it was. */
  left: boolean;
  held: boolean;
  hour12: boolean;
}

/** One event, however it is drawn. */
// inside a canvas: one event, as a block or a bar
export const Event = memo(function Event({ one, style, bar, long, thin, before, after, small, look }: {
  one: Placed;
  style: React.CSSProperties;
  /** On one line, over days. */
  bar?: boolean;
  /** Minutes, for how much fits. */
  long?: number;
  /** So narrow that words are cut off instead of broken. */
  thin?: boolean;
  before?: boolean;
  after?: boolean;
  /** Only the time and the title, in a month. */
  small?: boolean;
  look: Look;
}) {
  const { seen } = one;
  const off = seen.status === 'cancelled' || seen.answer === 'no';
  const asks = seen.invited === true && !seen.answer;
  const kind = one.light ? 'light' : off ? 'off' : asks || seen.status === 'maybe' || seen.answer === 'maybe' ? 'open' : seen.busy || one.days ? 'busy' : 'free';
  const room = long ?? 60;
  const Mark = one.light ? (one.done ? Check : Circle) : seen.private ? Lock : seen.repeats && !small && room > 40 ? Repeat2 : undefined;
  return (
    <button
      type="button"
      className="cal-event"
      data-enter={look.held ? undefined : 'one'}
      data-uid={look.held ? undefined : one.uid}
      data-held={look.held || undefined}
      data-kind={kind}
      data-bar={bar || undefined}
      data-line={small && !one.days || undefined}
      data-chosen={look.chosen || undefined}
      data-left={look.left || undefined}
      data-before={before || undefined}
      data-after={after || undefined}
      data-thin={thin || undefined}
      data-short={room <= 40 || undefined}
      aria-label={spoken(one, look.hour12)}
      aria-hidden={look.held || undefined}
      tabIndex={look.held ? -1 : 0}
      style={{ ...style, '--own': tintColor(one.tint) } as React.CSSProperties}
    >
      <span>
        {small && !one.days && !one.light && <i />}
        <b>{Mark && <Mark size={12} strokeWidth={2.2} aria-hidden />}{one.title}</b>
        {!one.days && (bar ? <small>{time(one.from, look.hour12)}</small> : <small>{room > 40 ? `${time(one.from, look.hour12)} – ${time(one.to, look.hour12)}` : time(one.from, look.hour12)}</small>)}
        {!bar && room >= 75 && seen.place && <small>{seen.place}</small>}
      </span>
      {one.moves && !one.light && !small && !before && <u data-grip="start" />}
      {one.moves && !one.light && !small && !after && <u data-grip="end" />}
    </button>
  );
});
