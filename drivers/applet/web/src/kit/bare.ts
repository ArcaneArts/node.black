// What a browser has and a bare engine does not, as far as an app needs it. The
// server tries apps in one that has the language and nothing else. This has to
// come before React, which looks for a clock when it is loaded.

interface Timer {
  id: number;
  at: number;
  does: () => void;
}
let timers: Timer[] = [];
let next = 1;
let passed = 0;
/** What an app does later than this is not waited for. */
const PATIENCE = 5000;

/** Does what comes next by the clock, without waiting for it. Says no if there is
 * nothing more. */
export function tick(): boolean {
  timers.sort((a, b) => a.at - b.at || a.id - b.id);
  const first = timers.shift();
  if (!first || first.at > PATIENCE) return false;
  passed = Math.max(passed, first.at);
  first.does();
  return true;
}

const scope = globalThis as unknown as Record<string, unknown>;
const later = (does: () => void, ms = 0): number => {
  const id = next++;
  timers.push({ id, at: passed + Math.max(0, Number(ms) || 0), does });
  return id;
};
const never = (id: number): void => { timers = timers.filter((one) => one.id !== id); };
const quiet = (): void => {};
if (scope['setTimeout'] === undefined) {
  Object.assign(scope, {
    self: scope, setTimeout: later, clearTimeout: never, clearInterval: never,
    // Once is enough to see what it does.
    setInterval: later,
    queueMicrotask: (does: () => void) => { void Promise.resolve().then(does); },
    console: { log: quiet, info: quiet, warn: quiet, error: quiet, debug: quiet },
  });
}

/** Makes the clock show a moment, in a zone that is `ahead` minutes before UTC. */
export function setClock(now: number, ahead: number, zone = 'UTC'): void {
  const Real = Date;
  const off = ahead * 60_000;
  const shifted = (at: Date): Date => new Real(at.getTime() + off);
  class Here extends Real {
    constructor(...given: unknown[]) {
      if (given.length === 0) super(now + passed);
      else if (given.length === 1) super(given[0] instanceof Real ? given[0].getTime() : typeof given[0] === 'string' && /^\d{4}-\d\d-\d\dT[\d:.]+$/.test(given[0]) ? Real.parse(`${given[0]}Z`) - off : (given[0] as number));
      else super(Real.UTC(...(given as [number, number])) - off);
    }
    static override now(): number { return now + passed; }
    override getFullYear(): number { return shifted(this).getUTCFullYear(); }
    override getMonth(): number { return shifted(this).getUTCMonth(); }
    override getDate(): number { return shifted(this).getUTCDate(); }
    override getDay(): number { return shifted(this).getUTCDay(); }
    override getHours(): number { return shifted(this).getUTCHours(); }
    override getMinutes(): number { return shifted(this).getUTCMinutes(); }
    override getTimezoneOffset(): number { return -ahead; }
    override setHours(h: number, m = this.getMinutes(), s = this.getUTCSeconds(), ms = this.getUTCMilliseconds()): number { const at = shifted(this); at.setUTCHours(h, m, s, ms); return this.setTime(at.getTime() - off); }
    override setMinutes(m: number, s = this.getUTCSeconds(), ms = this.getUTCMilliseconds()): number { return this.setHours(this.getHours(), m, s, ms); }
    override setDate(day: number): number { const at = shifted(this); at.setUTCDate(day); return this.setTime(at.getTime() - off); }
    override setMonth(month: number, day = this.getDate()): number { const at = shifted(this); at.setUTCMonth(month, day); return this.setTime(at.getTime() - off); }
    override setFullYear(year: number, month = this.getMonth(), day = this.getDate()): number { const at = shifted(this); at.setUTCFullYear(year, month, day); return this.setTime(at.getTime() - off); }
    override toLocaleDateString(_?: unknown, how?: Intl.DateTimeFormatOptions): string { return written(this, { ...(how ?? { year: 'numeric', month: 'numeric', day: 'numeric' }) }); }
    override toLocaleTimeString(_?: unknown, how?: Intl.DateTimeFormatOptions): string { return written(this, how ?? { hour: '2-digit', minute: '2-digit' }); }
    override toLocaleString(_?: unknown, how?: Intl.DateTimeFormatOptions): string { return written(this, how ?? { year: 'numeric', month: 'numeric', day: 'numeric', hour: '2-digit', minute: '2-digit' }); }
  }
  scope['Date'] = Here;
  if (scope['Intl'] === undefined) {
    scope['Intl'] = {
      // Functions and not classes, because both work without `new`.
      DateTimeFormat: function (_?: unknown, how: Intl.DateTimeFormatOptions = {}) {
        const whole: Intl.DateTimeFormatOptions = Object.keys(how).length > 0 ? how : { year: 'numeric', month: 'numeric', day: 'numeric' };
        return { format: (at: Date | number = new Here()) => written(new Here(at instanceof Real ? at.getTime() : at), whole), resolvedOptions: () => ({ timeZone: zone }) };
      },
      NumberFormat: function () { return { format: (n: number) => n.toLocaleString() }; },
    };
  }
}

const DAYS = ['Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday'];
const MONTHS = ['January', 'February', 'March', 'April', 'May', 'June', 'July', 'August', 'September', 'October', 'November', 'December'];
/** Close to what a browser writes. It is for reading and not for comparing. */
function written(at: Date, how: Intl.DateTimeFormatOptions): string {
  const two = (n: number): string => String(n).padStart(2, '0');
  const full = !how.weekday && !how.year && !how.month && !how.day && !how.hour && !how.minute;
  const { weekday, year, month, day, hour, minute } = { ...(full && (how.dateStyle || !how.timeStyle) && { year: 'numeric', month: 'short', day: 'numeric' }), ...(full && how.timeStyle && { hour: '2-digit', minute: '2-digit' }), ...how } as Intl.DateTimeFormatOptions;
  const name = MONTHS[at.getMonth()] as string;
  const date = [weekday && (weekday === 'long' ? DAYS[at.getDay()] : DAYS[at.getDay()]?.slice(0, 3)), day && String(at.getDate()), month && (month === 'long' ? name : month === 'short' ? name.slice(0, 3) : `/${at.getMonth() + 1}/`), year && String(at.getFullYear())];
  const time = hour || minute ? [hour && two(at.getHours()), minute && two(at.getMinutes())].filter(Boolean).join(':') : '';
  return [date.filter(Boolean).join(' ').replace(/ ?\/ ?/g, '/').replace(/\/$/, ''), time].filter(Boolean).join(', ');
}
