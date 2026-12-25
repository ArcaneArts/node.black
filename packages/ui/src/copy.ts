/** Copies text, and says whether that worked. Without encryption, as on many a
 * server at home, a browser has no clipboard to give, and this asks for it the
 * old way. It has to come from a press or a key. */
export async function copyText(text: string): Promise<boolean> {
  if (typeof navigator !== 'undefined' && navigator.clipboard) return navigator.clipboard.writeText(text).then(() => true, () => false);
  // Something has to be selected, or some browsers do nothing. A part of the
  // page and not a field, because a dialog takes the focus back.
  const mark = document.createElement('span');
  mark.textContent = text;
  mark.style.cssText = 'position:fixed;top:0;opacity:0;white-space:pre;user-select:text;-webkit-user-select:text';
  let taken = false;
  const give = (e: ClipboardEvent) => {
    e.preventDefault();
    e.stopImmediatePropagation();
    e.clipboardData?.setData('text/plain', text);
    taken = true;
  };
  const selection = getSelection();
  const before = selection && selection.rangeCount > 0 ? selection.getRangeAt(0) : null;
  document.body.append(mark);
  document.addEventListener('copy', give, { capture: true });
  try {
    selection?.selectAllChildren(mark);
    return document.execCommand('copy') && taken;
  } catch {
    return false;
  } finally {
    document.removeEventListener('copy', give, { capture: true });
    selection?.removeAllRanges();
    if (before) selection?.addRange(before);
    mark.remove();
  }
}

/** What an app on a phone does better than a page: a clipboard that forgets by
 * itself, and a blank picture for the list of open apps. */
export interface Discreet {
  copy: (text: string, seconds: number) => Promise<void>;
  /** Whether something is on the screen that must not be in a picture of it. */
  cover: (on: boolean) => void;
}
let discreet: Discreet | undefined;
let covers = 0;
/** Says what this device can do. Called once, by the app. */
export const beDiscreet = (how: Discreet): void => { discreet = how; };
/** Something is on the screen that must not be in a picture, until what this
 * returns is called. */
export function coverUntil(): () => void {
  covers += 1;
  if (covers === 1) discreet?.cover(true);
  return () => { covers -= 1; if (covers === 0) discreet?.cover(false); };
}

/** How long a secret stays in the clipboard. */
export const CLEARS = 60_000;
/** Ends the wait of the last one. */
let forget = () => {};

/** Copies something that must not lie around, and takes it out of the clipboard
 * after a minute. `get` may take a while, such as when somebody has to show first
 * who they are, and gives null if they changed their mind. */
export async function copySecret(get: () => string | null | Promise<string | null>): Promise<'copied' | 'left' | 'refused'> {
  const got = get();
  if (got === null) return 'left';
  if (discreet) {
    const it = await got;
    if (it === null) return 'left';
    // The phone looks after the rest, also when the app is closed by then.
    return discreet.copy(it, CLEARS / 1000).then(() => 'copied' as const, () => 'refused' as const);
  }
  let worked = false;
  let text: string | null;
  if (typeof got === 'string') {
    text = got;
    worked = await copyText(got);
  } else {
    // The browser only allows this right after a press. So it is asked now, and
    // hears later what to copy.
    const copying = typeof ClipboardItem === 'function' && typeof navigator.clipboard?.write === 'function'
      ? navigator.clipboard.write([new ClipboardItem({ 'text/plain': got.then((it) => { if (it === null) throw new DOMException('left', 'AbortError'); return new Blob([it], { type: 'text/plain' }); }) })]).then(() => true, () => false)
      : null;
    copying?.catch(() => {});
    text = await got;
    if (text === null) return 'left';
    worked = (await copying) ?? false;
    if (!worked) worked = await copyText(text);
  }
  if (!worked) return 'refused';
  clearLater(text);
  return 'copied';
}

/** What is in the clipboard, where the browser lets us look without asking. */
async function now(): Promise<string | undefined> {
  try {
    const may = await navigator.permissions.query({ name: 'clipboard-read' as PermissionName });
    return may.state === 'granted' ? await navigator.clipboard.readText() : undefined;
  } catch {
    return undefined;
  }
}

function clearLater(text: string): void {
  forget();
  const over = new AbortController();
  const { signal } = over;
  const timer = setTimeout(() => void clear(), CLEARS);
  forget = () => { clearTimeout(timer); over.abort(); forget = () => {}; };
  const done = forget;
  // Somebody copied something else, and that is theirs to keep.
  for (const one of ['copy', 'cut'] as const) document.addEventListener(one, (e) => { if (e.isTrusted) done(); }, { signal });
  const clear = async () => {
    if (signal.aborted) return;
    if (document.hasFocus()) {
      const there = await now();
      if (signal.aborted) return;
      // An empty clipboard is not something every browser can make.
      if ((there !== undefined && there !== text) || (await copyText('')) || (await copyText(' '))) return done();
    }
    // A browser may only do it for somebody who is there. The next press will do.
    const again = () => { waits.abort(); void clear(); };
    const waits = new AbortController();
    const until = AbortSignal.any([signal, waits.signal]);
    addEventListener('focus', again, { signal: until });
    for (const one of ['pointerup', 'keydown'] as const) addEventListener(one, again, { signal: until, capture: true });
  };
}
