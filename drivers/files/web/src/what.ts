// What a file is, by its name. Its contents decide only when the name says
// nothing.
//
// To add a viewer: a name for it in `What`, the endings it is for in `ENDINGS`,
// an icon in `icons.ts`, and what draws it in `viewers.tsx`. If the file is text
// that can be changed, `writtenAs` says so, and the page offers both.

import { formatOf } from '@node-black/settings';

export type What = 'picture' | 'page' | 'rich' | 'code' | 'plain' | 'log' | 'env' | 'video' | 'sound' | 'pdf' | 'web' | 'grid' | 'font' | 'archive' | 'mailbox' | 'people' | 'reading' | 'other';

const ENDINGS: Readonly<Record<Exclude<What, 'other'>, string>> = {
  picture: 'png apng jpg jpeg jfif gif webp avif svg bmp ico heic heif tif tiff psd psb tga qoi dds ppm pgm pbm pnm pam dng cr2 cr3 nef nrw arw srf sr2 orf rw2 raf pef srw 3fr erf kdc mrw iiq rwl',
  page: 'md markdown',
  rich: 'rtf',
  plain: 'txt text srt vtt',
  log: 'log',
  code: 'rs ts tsx js jsx mjs cjs py go rb php java kt swift c h cpp hpp cc cs m mm lua sql sh bash zsh fish ps1 toml json jsonc yaml yml xml css scss less vue svelte dart zig nim ex exs erl hs ml clj scala r jl pl tf proto graphql gradle ini cfg conf diff patch lock nix properties tex',
  // Shown as names with hidden values. `ENV` below has the rest of the names.
  env: 'env',
  web: 'html htm xhtml',
  video: 'mp4 mov webm m4v mkv ogv 3gp avi wmv asf flv mpg mpeg m2ts mts vob mxf',
  sound: 'mp3 wav m4a aac flac ogg oga opus weba aif aiff caf wma amr ac3 ape wv mka',
  pdf: 'pdf',
  font: 'ttf otf woff woff2',
  // Tables, whoever made them.
  grid: 'csv tsv tab xlsx xlsm ods',
  // From other programs. The server gives their text.
  reading: 'ipynb docx docm pptx pptm odt odp eml',
  mailbox: 'mbox mbx',
  people: 'vcf vcard',
  archive: 'zip tar tgz gz',
};
const BY_ENDING = new Map(Object.entries(ENDINGS).flatMap(([what, all]) => all.split(' ').map((ending) => [ending, what as What] as const)));
const NAMES: Readonly<Record<string, What>> = { dockerfile: 'code', makefile: 'code', license: 'plain', copying: 'plain', authors: 'plain', codeowners: 'plain', '.gitignore': 'code', '.gitattributes': 'code', '.editorconfig': 'code', '.dockerignore': 'code' };

/** Logs that were put aside have a number or a day behind their name, and some
 * programs have a name of their own for them. */
const LOG = /\.log(?:[.-]\d[\w.-]*)?$|^syslog(?:[.-]\d+)*$|(?:^|[\w-])_log(?:[.-]\d+)*$|^(?:nohup|catalina)\.out$/i;
/** Files of variables for one place: `.env.local`, `.env.production.local`. */
const ENV = /^\.env(?:\.[\w-]+)*$/i;
/** Packed by themselves, such as `app.log.3.gz`. */
const PACKED = /\.gz$/i;
export const isPacked = (name: string): boolean => PACKED.test(name);

export function whatIs(name: string): What {
  if (LOG.test(name.replace(PACKED, ''))) return 'log';
  const dot = name.lastIndexOf('.');
  return NAMES[name.toLowerCase()] ?? (dot > 0 ? BY_ENDING.get(name.slice(dot + 1).toLowerCase()) : undefined) ?? (ENV.test(name) ? 'env' : 'other');
}
/** Word files that can be changed here. The older `.doc` cannot be, and one with
 * programs in it is only read. */
export const isWord = (name: string): boolean => /\.docx$/i.test(name);
/** What is shown as something else can still be text inside, and is changed as
 * that. */
export function writtenAs(name: string): 'code' | 'plain' | undefined {
  const what = whatIs(name);
  if (what === 'web' || what === 'env' || /\.ipynb$/i.test(name)) return 'code';
  if (what === 'log' && !isPacked(name)) return 'plain';
  return /\.(?:csv|tsv|tab|vcf|vcard)$/i.test(name) ? 'plain' : undefined;
}
/** What some texts can be drawn as, in place of their letters. They stay text, and
 * the page offers both. To add one: its name here, and its page in `TEXTS` in
 * `viewers.tsx`. */
export type Drawn = 'settings';
export const drawnAs = (name: string): Drawn | undefined => (formatOf(name) ? 'settings' : undefined);
export const isText = (what: What): what is 'page' | 'rich' | 'code' | 'plain' => what === 'page' || what === 'rich' || what === 'code' || what === 'plain';

/** Where the server puts what is in an archive, a letter or a mailbox. A folder in
 * an archive can have that name as well. */
export function isOurs(names: readonly string[], at: number): boolean {
  const before = names[at - 1];
  return /^(?:inside|parts|mails)$/.test(names[at] ?? '') && (before === undefined || /\.eml$/i.test(before) || isPacked(before) || ['archive', 'mailbox'].includes(whatIs(before)));
}

const endingOf = (name: string): string => name.slice(name.lastIndexOf('.') + 1).toLowerCase();

/** Every browser draws these. */
const DRAWN = new Set('png apng jpg jpeg jfif gif webp avif svg bmp ico'.split(' '));
/** Only some do, such as Safari. */
const SOME: Readonly<Record<string, string>> = { heic: 'image/heic', heif: 'image/heif', tif: 'image/tiff', tiff: 'image/tiff' };
/** What is known about this browser by now. */
const known = new Map<string, boolean>();
/** Many browsers can be asked before anything is loaded. */
interface Decoder { isTypeSupported(type: string): Promise<boolean> }
const decoder = (globalThis as { ImageDecoder?: Decoder }).ImageDecoder;
if (decoder) for (const [ending, type] of Object.entries(SOME)) decoder.isTypeSupported(type).then((can) => known.set(ending, can), () => {});

/** Whether this browser can draw a picture. Undefined if only trying shows that. */
export function draws(name: string): boolean | undefined {
  const ending = endingOf(name);
  return DRAWN.has(ending) || (ending in SOME ? known.get(ending) : false);
}
/** It was tried, and it cannot. */
export const cannotDraw = (name: string): unknown => known.set(endingOf(name), false);

/** Browsers draw these at any size, or have no smaller copy to ask for. */
const WHOLE = new Set(['svg', 'avif']);

/** The address of a small picture of a file, for a list. A folder with a
 * thousand photos would otherwise load all of them in full. Something that
 * another driver lists, such as a file in a repository, has no small copy. */
export function smallOf({ name, rev }: { name: string; rev: number | null }, address: (options?: { below?: string }) => string): string | undefined {
  if (whatIs(name) !== 'picture') return undefined;
  if (WHOLE.has(endingOf(name))) return address();
  if (rev !== null) return address({ below: 'small.jpg' });
  return DRAWN.has(endingOf(name)) ? address() : undefined;
}
