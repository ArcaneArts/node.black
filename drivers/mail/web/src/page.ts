// What a message says, made ready to be shown in a frame that can do nothing.

/** What the driver gives for one message, at `…/page.json`. */
export interface Page {
  text: string;
  /** Cleaned by the server. Nothing in it loads by itself. `data-picture` and
   * `data-outside` say where a picture is, below the message. */
  html?: string | null;
  /** How many pictures from outside it would like to show. */
  outside?: number;
  broken?: boolean;
  warnings?: readonly Warning[];
  invite?: Invite | null;
  unsubscribe?: { how: 'here' | 'page'; page?: string } | null;
}

export type Warning =
  | { what: 'other_name'; claims: string; is: string }
  | { what: 'known_name'; usual: string; is: string }
  | { what: 'several_senders'; who: readonly string[] }
  | { what: 'answers_elsewhere'; to: string }
  | { what: 'not_from_there'; domain: string }
  | { what: 'link'; says: string; goes: string }
  | { what: 'hidden_text' }
  | { what: 'no_sender' };

export type Moment = { at: number } | { day: string } | { clock: string; zone?: string } | null;

export interface Invite {
  method: string;
  title: string | null;
  place: string | null;
  text: string | null;
  start: Moment;
  end: Moment;
  repeats: string | null;
  from: { address: string; name: string | null } | null;
  who: readonly { address: string; name: string | null; says: string | null }[];
}

/** A warning in words. */
export function inWords(warning: Warning): string {
  switch (warning.what) {
    case 'other_name': return `It calls itself ${warning.claims}, and comes from ${warning.is}.`;
    case 'known_name': return `You know somebody with this name as ${warning.usual}. This comes from ${warning.is}.`;
    case 'several_senders': return `It names more than one sender: ${warning.who.join(', ')}.`;
    case 'answers_elsewhere': return `Answers go to ${warning.to}, and not to the sender.`;
    case 'not_from_there': return `The mail server found that this does not come from ${warning.domain}.`;
    case 'link': return `A link says ${warning.says} and leads to ${warning.goes}.`;
    case 'hidden_text': return 'It has text in it that is hidden from you.';
    case 'no_sender': return 'It does not say who sent it.';
    default: {
      const never: never = warning;
      return never;
    }
  }
}

const escaped = (text: string) => text.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;').replaceAll('"', '&quot;');

/** Addresses in a text become links. Everything is escaped first, so nothing in
 * it can be more than text. */
const linked = (text: string): string => escaped(text).replace(/\bhttps?:\/\/[^\s<>"']+[^\s<>"'.,;:!?)\]]/g, (one) => `<a href="${one}">${one}</a>`);

/** "On Thu, 24 Dec 2026", in the languages mail programs write it in most. */
const HALF = /^(On|Am|Le|El|Il|Op|Em|Den) .*\d{4}/;

/** Where the quoted part of a plain text begins: the line that says who wrote
 * it, or the first of the quoted lines that go on to the end. */
export function quoteAt(lines: readonly string[]): number {
  let at = lines.length;
  while (at > 0 && (lines[at - 1]?.trim() === '' || lines[at - 1]?.startsWith('>'))) at -= 1;
  const quoted = lines.slice(at).some((one) => one.startsWith('>'));
  if (!quoted) return lines.length;
  // "On Thursday Dana wrote:" can take two lines.
  for (const back of [1, 2]) {
    const line = lines.slice(Math.max(0, at - back), at).join(' ').trim();
    if (!/[:\uff1a]$/.test(line) || line.length >= 300 || !lines[at - back]?.trim()) continue;
    // Only a line that has a date can be the first half, so nobody's own words
    // are folded away with it.
    return back === 1 && HALF.test(lines[at - 2] ?? '') ? at - 2 : at - back;
  }
  return at;
}

/** A plain text as a page, with what it quotes folded away. */
export function textPage(text: string): string {
  const lines = text.replace(/\r\n/g, '\n').trimEnd().split('\n');
  const at = quoteAt(lines);
  const [said, quoted] = [lines.slice(0, at).join('\n').trimEnd(), lines.slice(at).join('\n').trim()];
  const old = quoted && `<details><summary aria-label="What it answers">…</summary><div class="quoted">${linked(quoted.replace(/^> ?/gm, ''))}</div></details>`;
  return `<div class="text">${linked(said)}</div>${old}`;
}

/** Where our server's files come from. In an app for a phone that is a scheme of
 * its own, such as `nbk:`, and not where the page is from. */
function sourceOf(address: (path: string) => string): string {
  if (typeof location === 'undefined') return '';
  const { origin, protocol } = new URL(address(''), location.href);
  return origin === 'null' ? protocol : origin;
}

/** Everything the frame may do: show, and open a link in a new tab. Pictures
 * only come from our own server, by its name: to Firefox, nothing is "self" in a
 * frame like ours. */
const policy = (address: (path: string) => string): string => `default-src 'none'; img-src ${sourceOf(address)} 'self' data: blob:; style-src 'unsafe-inline'; font-src 'none'; form-action 'none'; base-uri 'none'`;

/** Whether a page brings looks of its own. If not, it can look like ours. */
const isPainted = (html: string): boolean => /<table|\b(?:background|bgcolor|color)\b[^;"]*[:=]/i.test(html);

/** Puts the pictures in. The ones that came with the message always, and the
 * ones from outside only if `outside` says so. `address` is where the server has
 * what is below the message. */
function pictured(html: string, address: (path: string) => string, outside: boolean): string {
  const at = (path: string) => escaped(address(path));
  const own = html.replace(/\bdata-picture="([^"]+)"/g, (_, path: string) => `src="${at(path)}"`);
  if (!outside) return own.replace(/<img\b[^>]*\bdata-outside="[^"]+"[^>]*>/g, '<span class="gone" title="A picture from outside"></span>');
  return own.replace(/\bdata-outside="([^"]+)"/g, (_, path: string) => `src="${at(path)}"`).replace(/\bdata-outside-background="([^"]+)"/g, (_, path: string) => `background="${at(path)}"`);
}

/** Folds away what a page quotes at its end, with the line that says who wrote
 * it. Needs a browser, and gives the page back as it was without one. */
export function folded(html: string): string {
  if (typeof DOMParser === 'undefined' || !html.includes('<blockquote')) return html;
  const page = new DOMParser().parseFromString(html, 'text/html');
  const last = [...page.querySelectorAll('blockquote')].findLast((one) => !one.parentElement?.closest('blockquote'));
  if (!last) return html;
  const words = (from: (range: Range) => void) => { const range = page.createRange(); range.selectNodeContents(page.body); from(range); return range.toString().trim(); };
  // Somebody who answers below a quote wants both to be seen.
  if (words((range) => range.setStartAfter(last)) !== '' || words((range) => range.setEndBefore(last)) === '') return html;
  const box = page.createElement('details');
  box.innerHTML = '<summary aria-label="What it answers">…</summary>';
  const intro = last.previousElementSibling;
  last.before(box);
  if (intro && /[:\uff1a]\s*$/.test(intro.textContent ?? '') && (intro.textContent ?? '').length < 300) box.append(intro);
  box.append(last);
  return page.body.innerHTML;
}

/** The whole document for the frame. Over plain HTTP a browser looks up the server
 * of each link before anybody presses it, and a link with a name of its own for
 * everybody would tell that the letter was opened. */
export function frameOf(page: Page, colors: string, address: (path: string) => string = () => '', outside = false): string {
  const html = page.html ? folded(pictured(page.html, address, outside)) : undefined;
  return `<!doctype html><html><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="${policy(address)}"><meta name="referrer" content="no-referrer"><meta http-equiv="x-dns-prefetch-control" content="off"><base target="_blank">`
    + `<style>${colors}${STYLE}</style></head><body class="${page.html && isPainted(page.html) ? 'rich' : 'plain'}">${html ?? textPage(page.text)}</body></html>`;
}

/** Whether it is shown on white paper of its own. */
export const isRich = (page: Page): boolean => Boolean(page.html && isPainted(page.html));

// inside a canvas: the frame around a letter from a stranger, in frame.tsx
const STYLE = `
html{overflow:hidden;color-scheme:light dark}
/* A frame is see-through only if it is as dark as the page around it. */
html:has(.rich){color-scheme:light}
/* The space above the first and below the last line is part of its height. */
body{display:flow-root;margin:0;overflow-wrap:anywhere;font:14px/1.5 -apple-system,BlinkMacSystemFont,"Segoe UI",system-ui,sans-serif}
body.plain{background:transparent;color:var(--text)}
/* Somebody else's colors were chosen for white paper. */
body.rich{background:#fff;color:#19191a;padding:16px;border-radius:10px;box-sizing:border-box;overflow-x:auto}
.text,.quoted{white-space:pre-wrap}
.quoted{margin:8px 0 0;padding-left:14px;color:var(--muted)}
a{color:inherit;text-decoration:underline;text-underline-offset:2px}
summary{display:inline-block;list-style:none;margin-top:10px;padding:0 9px;height:20px;line-height:14px;border-radius:7px;background:var(--fill-2);color:var(--muted);cursor:default}
summary::-webkit-details-marker{display:none}
img{max-width:100%;height:auto}
.gone{display:inline-block;width:14px;height:14px;border-radius:4px;background:rgb(0 0 0/8%)}
table{max-width:100%}
`;
