// When a part of the page cannot be drawn. Without this, React takes all of the
// page away and leaves an empty window.

import { Component, type ReactNode, useEffect, useState } from 'react';
import { Loading, Nothing } from './tell.tsx';

/** Draws `broken` in place of what is inside when that fails, and leaves the rest of
 * the page alone. It tries again when `on` changes, such as the address. */
export class Caught extends Component<{ on?: string; broken: (wrong: unknown, again: () => void) => ReactNode; children: ReactNode }, { wrong: unknown; is: boolean }> {
  override state = { wrong: undefined as unknown, is: false };
  static getDerivedStateFromError(wrong: unknown) {
    return { wrong, is: true };
  }
  override componentDidUpdate(before: { on?: string }) {
    if (this.state.is && before.on !== this.props.on) this.again();
  }
  again = () => this.setState({ wrong: undefined, is: false });
  override render() {
    return this.state.is ? this.props.broken(this.state.wrong, this.again) : this.props.children;
  }
}

/** Whether a part of the app itself did not come. Every browser has other words for
 * it, and Vite has some for a style sheet. */
export const isMissing = (wrong: unknown): boolean =>
  wrong instanceof Error && /dynamically imported module|importing a module script failed|unable to preload css/i.test(wrong.message);

const LAST = 'nb-loaded-again';
/** Not twice in a row, or a file that is really gone would go round and round. A
 * browser that keeps nothing cannot say when it was, so somebody has to press. */
function mayLoadAgain(): boolean {
  try {
    const last = Number(sessionStorage.getItem(LAST) ?? 0);
    sessionStorage.setItem(LAST, String(Date.now()));
    return Date.now() - last > 30_000;
  } catch {
    return false;
  }
}

/** What stands where a page or a dialog would. After the server was updated, a page
 * that was open before asks for files that are gone. The new version has them, so it
 * is loaded, unless there is a call that would end with that. */
export function Broken({ wrong, again }: { wrong: unknown; again: () => void }) {
  const missing = isMissing(wrong);
  const [state, setState] = useState<'looking' | 'away' | 'new' | 'broken'>(missing ? 'looking' : 'broken');
  useEffect(() => {
    if (!missing) return;
    let wanted = true;
    fetch(location.href, { cache: 'no-store' }).then((answer) => {
      if (!wanted) return;
      if (!answer.ok) setState('away');
      else if (!document.querySelector('.nb-during:not(:empty)') && mayLoadAgain()) location.reload();
      else setState('new');
    }, () => { if (wanted) setState('away'); });
    return () => { wanted = false; };
  }, [missing]);
  const load = { label: 'Load the page again', does: () => location.reload() };
  if (state === 'looking') return <Loading />;
  if (state === 'away') return <Nothing title="This page is not here yet" act={load}>The server cannot be reached right now, and this device does not have this page.</Nothing>;
  if (state === 'new') return <Nothing title="There is a newer version" act={load}>This page belongs to it. Loading it again takes a moment.</Nothing>;
  return <Nothing title="This page did not come up" act={{ label: 'Try again', does: again }} others={[load]}>Something in it is broken. Everything else still works, and nothing you saved is lost.</Nothing>;
}
