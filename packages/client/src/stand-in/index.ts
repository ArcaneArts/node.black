// A server in memory with a made-up organization, for tests, for pictures, and
// for building screens before their driver exists.

import { play, type StandIn, type World } from './server.ts';
import { THEN, tidewater } from './seed.ts';

/** What a played driver throws when it refuses something. */
export { Problem } from '../wire.ts';
export { type Acting, play, type PlayedDriver, type Seed, type StandIn, type World } from './server.ts';
export { ARCHIVE, DRIVERS, LONG, LONG_FOLDER, THEN, tidewater } from './seed.ts';
export { art } from './art.ts';
/** What a played driver throws to refuse something. */
export { Problem } from '../wire.ts';

/** `standIn()` is Tidewater, seen by Sam. Pass a change to the world to add
 * your own nodes and drivers. */
export function standIn({ me = 'sam', now = () => THEN, wait = 0, world = (one) => one }: { me?: string; now?: () => number; wait?: number; world?: (tidewater: World) => World } = {}): StandIn {
  return play(world(tidewater(now())), { me, now, wait });
}
