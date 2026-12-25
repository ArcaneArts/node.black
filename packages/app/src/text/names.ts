// What a text is called, and the file name that goes with it.

/** What people call a file that is one text: its name without the ending. */
export const titleOf = (name: string): string => name.replace(/(?!^)\.(?:md|markdown)$/i, '');

/** A file name for a title. Leaves out what some system does not allow in one. */
export function nameFor(title: string): string {
  // Signs that a path, Windows or a terminal would trip over.
  const plain = title.normalize('NFC').replace(/[\u0000-\u001f\u007f<>:"/\\|?*]+/g, ' ').replace(/\s+/g, ' ').trim();
  const short = [...plain].slice(0, 80).join('').replace(/^[. ]+|[. ]+$/g, '');
  return `${/^(?:con|prn|aux|nul|com\d|lpt\d)$/i.test(short) ? `${short} note` : short || 'new note'}.md`;
}

/** The title inside a text: its first heading, or how it begins. */
export function headOf(text: string, words: (markdown: string) => string): string {
  const body = text.replace(/^\uFEFF?---\r?\n[^]*?\r?\n---\r?\n/, '');
  const line = body.split(/\r?\n/).find((one) => one.trim() && !/^\s*(?:#+|[-*_]{3,}|`{3}.*|\|.*)\s*$/.test(one)) ?? '';
  return words(line).split('\n')[0]?.trim() ?? '';
}
