import type { Page } from 'playwright';
import type { Editor } from '../src/index.ts';

export interface Check {
  name: string;
  /** The case of the workbench it starts with. */
  at: string;
  phone?: true;
  /** Needs something only this browser can be asked to do. */
  only?: 'chromium' | 'webkit';
  /** Files that arrive late, as on a bad connection: when the check says so. */
  slow?: RegExp;
  /** Throws if something is wrong. */
  run: (page: Page) => Promise<void>;
}

export interface Bench {
  editor: Editor;
  opened: unknown[];
  said: unknown[];
  compare: { count: { added: number; removed: number }; next: () => void };
}

export function same<T>(got: T, want: T, what = 'got'): void {
  if (JSON.stringify(got) !== JSON.stringify(want)) throw new Error(`${what}: ${JSON.stringify(got)}\n     wanted ${JSON.stringify(want)}`);
}
export function must(ok: boolean, why: string): asserts ok {
  if (!ok) throw new Error(why);
}

/** The file as it is now. */
export const text = (page: Page) => page.evaluate(() => (window as unknown as Bench).editor.text);
/** What somebody sees, without the bar. */
export const seen = (page: Page) => page.locator('.cm-content').first().innerText();
export const press = async (page: Page, ...keys: string[]) => {
  for (const key of keys) await page.keyboard.press(key);
};
/** Puts the cursor right after these words, or on them if asked to. */
export const goTo = async (page: Page, words: string, select = false) => {
  await page.evaluate(([find, whole]) => {
    const { editor } = window as unknown as Bench;
    const at = editor.text.indexOf(find);
    if (at < 0) throw new Error(`no "${find}" in the text`);
    editor.view.dispatch({ selection: whole ? { anchor: at, head: at + find.length } : { anchor: at + find.length }, userEvent: 'select' });
    editor.focus();
  }, [words, select] as const);
};
/** Pastes the way a browser does, with several kinds of the same thing. */
export const paste = (page: Page, kinds: Record<string, string>) => page.evaluate((all) => {
  const data = new DataTransfer();
  for (const [kind, words] of Object.entries(all)) data.setData(kind, words);
  const event = new ClipboardEvent('paste', { bubbles: true, cancelable: true, clipboardData: data });
  (document.activeElement ?? document.body).dispatchEvent(event);
}, kinds);
