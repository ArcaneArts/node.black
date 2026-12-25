// The last page before the app opens for the first time on a computer: what should always be here?

import { Act, Front, Loading, say, size, Strip, Strong, Switch, Text } from '@node-black/ui';
import { FolderPlus } from 'lucide-react';
import { useEffect, useState } from 'react';

/** Something that can be on this computer. */
export interface Choice {
  ref: string;
  name: string;
  /** With everything in it. Null if nobody can say, because of something closed in it. */
  bytes: number | null;
  /** Their own folder. */
  mine: boolean;
}

export interface Keeps {
  /** What there is, their own folder first, and how much room this computer has. */
  look: () => Promise<{ choices: readonly Choice[]; free: number | null }>;
  /** Keeps these from now on. `starts` is whether the app starts with the computer. */
  done: (refs: readonly string[], starts: boolean) => Promise<void>;
  /** Asks for a folder of this computer and syncs it. Its name, or null if they changed their mind. */
  bring: () => Promise<string | null>;
}

/** This many are in sight. The rest waits behind a button. */
const FEW = 6;
/** Their own folder is chosen to begin with, if it takes no more than this part of what is free. */
const MODEST = 0.25;

export function KeepHere({ device, keeps, onDone }: {
  /** `this Mac` */
  device: string;
  keeps: Keeps;
  onDone: () => void;
}) {
  const [there, setThere] = useState<{ choices: readonly Choice[]; free: number | null } | null>(null);
  const [away, setAway] = useState(false);
  const [on, setOn] = useState<ReadonlySet<string>>(new Set());
  const [starts, setStarts] = useState(false);
  const [all, setAll] = useState(false);
  const [busy, setBusy] = useState(false);
  const [round, setRound] = useState(0);
  useEffect(() => {
    let gone = false;
    setAway(false);
    keeps.look().then((found) => {
      if (gone) return;
      const fits = (one: Choice) => found.free === null || (one.bytes ?? 0) <= found.free * MODEST;
      setOn(new Set(found.choices.filter((one) => one.mine && fits(one)).map((one) => one.ref)));
      setThere(found);
    }, () => { if (!gone) setAway(true); });
    return () => { gone = true; };
  }, [keeps, round]);

  const choices = there?.choices ?? [];
  const chosen = choices.filter((one) => on.has(one.ref));
  const takes = chosen.reduce((sum, one) => sum + (one.bytes ?? 0), 0);
  /** Only an Admin may see how large something is. */
  const some = chosen.some((one) => one.bytes === null) ? 'More than ' : '';
  const free = there?.free ?? null;
  const over = free !== null && takes > free;
  const shown = all || choices.length <= FEW + 1 ? choices : choices.slice(0, FEW);
  const turn = (ref: string, to: boolean) => setOn((now) => { const next = new Set(now); if (to) next.add(ref); else next.delete(ref); return next; });

  return (
    <Front title={`What should always be on ${device}?`} note="It is here as ordinary files, also without a connection. Everything else opens when you need it.">
      {away ? <Strip tone="quiet">The server does not answer right now. You are asked again the next time the app starts, or you choose with <Strong>Always sync</Strong> in the menu of any folder.</Strip>
        : there === null ? <Loading />
        : shown.map((one) => (
          <Switch
            key={one.ref} name={one.mine ? 'Your own folder' : one.name} on={on.has(one.ref)} onSwitch={(to) => turn(one.ref, to)}
            {...(one.bytes !== null && { note: one.bytes === 0 ? 'Empty' : size(one.bytes) })}
          />
        ))}
      {shown.length < choices.length && <Act plain do={{ label: `Show all ${choices.length}`, does: () => setAll(true) }} />}
      {over ? <Strip title={`${size(takes)} do not fit.`}>{device[0]?.toUpperCase()}{device.slice(1)} has {size(free)} free.</Strip>
        : free !== null && <Text quiet small>{takes > 0 ? `${some}${size(takes)} of the ${size(free)} that are free` : `${size(free)} are free`}</Text>}
      <Act plain do={{ label: 'Sync a folder I have', icon: FolderPlus, does: () => void keeps.bring().then((name) => { if (name) say(`${name} is syncing`); }, (e: unknown) => say(e instanceof Error ? e.message : String(e))) }} />
      {/* "Not now" keeps nothing, so there is nothing to switch either. */}
      {!away && <Switch name={`Start with ${device}`} note={`${device === 'this Mac' ? 'In the menu bar' : 'Beside the clock'}, without a window. Then everything is in step before you look.`} on={starts} onSwitch={setStarts} />}
      {away && <Act main do={{ label: 'Try again', does: () => setRound(round + 1) }} />}
      {/* Nobody has chosen anything while there is nothing to choose from. */}
      {away ? <Act plain do={{ label: 'Not now', does: onDone }} /> : <Act
        main busy={busy}
        do={{
          label: 'Done', not: () => (there === null ? 'What there is has not arrived yet' : over ? 'Choose less, so that it fits' : undefined),
          does: () => {
            setBusy(true);
            keeps.done(chosen.map((one) => one.ref), starts).then(onDone, (e: unknown) => { setBusy(false); say(e instanceof Error ? e.message : String(e)); });
          },
        }}
      />}
    </Front>
  );
}
