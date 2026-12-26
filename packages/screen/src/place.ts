// Where on this screen a dot of that one is, and the other way round.

export interface Size { width: number; height: number }
/** How large that screen is shown, and which dot of it is at the top left. */
export interface Look { scale: number; x: number; y: number }

/** All of it in sight, in the middle. */
export function whole(there: Size, here: Size): Look {
  const scale = Math.min(here.width / there.width, here.height / there.height) || 1;
  return inside({ scale, x: 0, y: 0 }, there, here);
}

/** Keeps it from being pushed out of sight. What is smaller than the window is in the
 * middle of it. */
export function inside({ scale, x, y }: Look, there: Size, here: Size): Look {
  const keep = (at: number, long: number, room: number) => {
    const seen = room / scale;
    return seen >= long ? (long - seen) / 2 : Math.min(long - seen, Math.max(0, at));
  };
  return { scale, x: keep(x, there.width, here.width), y: keep(y, there.height, here.height) };
}

export const dotAt = ({ scale, x, y }: Look, at: { x: number; y: number }): { x: number; y: number } => ({ x: Math.round(at.x / scale + x), y: Math.round(at.y / scale + y) });

/** Makes it larger or smaller around a place, which stays where it is. */
export function zoom(look: Look, by: number, around: { x: number; y: number }, there: Size, here: Size): Look {
  const least = whole(there, here).scale;
  const scale = Math.min(Math.max(look.scale * by, least), Math.max(4, least));
  const stays = { x: around.x / look.scale + look.x, y: around.y / look.scale + look.y };
  return inside({ scale, x: stays.x - around.x / scale, y: stays.y - around.y / scale }, there, here);
}

/** Moves just as far as it takes to have a dot in sight, with some room around it. */
export function follow(look: Look, dot: { x: number; y: number }, there: Size, here: Size): Look {
  const edge = 60 / look.scale;
  const to = (at: number, first: number, seen: number) => (at < first + edge ? at - edge : at > first + seen - edge ? at - seen + edge : first);
  return inside({ scale: look.scale, x: to(dot.x, look.x, here.width / look.scale), y: to(dot.y, look.y, here.height / look.scale) }, there, here);
}
