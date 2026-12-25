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
