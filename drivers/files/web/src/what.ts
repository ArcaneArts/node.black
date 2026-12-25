// What a file is, by its name. Its contents decide only when the name says
// nothing.

export type What = 'picture' | 'page' | 'code' | 'plain' | 'video' | 'sound' | 'pdf' | 'web' | 'reading' | 'other';

const ENDINGS: Readonly<Record<Exclude<What, 'other'>, string>> = {
  picture: 'png jpg jpeg gif webp avif svg heic bmp ico',
  page: 'md markdown',
  plain: 'txt text log csv tsv srt vtt',
  code: 'rs ts tsx js jsx mjs cjs py go rb php java kt swift c h cpp hpp cc cs m mm lua sql sh bash zsh fish ps1 toml json jsonc yaml yml xml css scss less vue svelte dart zig nim ex exs erl hs ml clj scala r jl pl tf proto graphql gradle ini cfg conf env diff patch lock nix properties tex ipynb',
  web: 'html htm xhtml',
  video: 'mp4 mov webm m4v mkv',
  sound: 'mp3 wav m4a aac flac ogg opus',
  pdf: 'pdf',
  // From other programs. The server gives their text.
  reading: 'docx docm xlsx xlsm pptx pptm odt ods odp eml mbox vcf vcard zip tar tgz gz',
};
const BY_ENDING = new Map(Object.entries(ENDINGS).flatMap(([what, all]) => all.split(' ').map((ending) => [ending, what as What] as const)));
const NAMES: Readonly<Record<string, What>> = { dockerfile: 'code', makefile: 'code', license: 'plain', copying: 'plain', authors: 'plain', codeowners: 'plain', '.gitignore': 'code', '.gitattributes': 'code', '.editorconfig': 'code', '.dockerignore': 'code', '.env': 'code' };

export function whatIs(name: string): What {
  const dot = name.lastIndexOf('.');
  return NAMES[name.toLowerCase()] ?? (dot > 0 ? BY_ENDING.get(name.slice(dot + 1).toLowerCase()) : undefined) ?? 'other';
}
export const isText = (what: What): what is 'page' | 'code' | 'plain' => what === 'page' || what === 'code' || what === 'plain';

/** Pictures that the server can make smaller. */
const SHRINK = new Set(['png', 'jpg', 'jpeg', 'gif', 'webp', 'bmp', 'ico']);
/** Browsers draw these at any size, or have no smaller copy to ask for. */
const WHOLE = new Set(['svg', 'avif']);

/** The address of a small picture of a file, for a list. A folder with a
 * thousand photos would otherwise load all of them in full. Something that
 * another driver lists, such as a file in a repository, has no small copy. */
export function smallOf({ name, rev }: { name: string; rev: number | null }, address: (options?: { below?: string }) => string): string | undefined {
  const ending = name.slice(name.lastIndexOf('.') + 1).toLowerCase();
  if (whatIs(name) !== 'picture') return undefined;
  if (WHOLE.has(ending) || (SHRINK.has(ending) && rev === null)) return address();
  return SHRINK.has(ending) ? address({ below: 'small.jpg' }) : undefined;
}
