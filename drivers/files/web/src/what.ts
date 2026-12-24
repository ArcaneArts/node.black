// What a file is, by its name. Its contents decide only when the name says
// nothing.

export type What = 'picture' | 'page' | 'code' | 'plain' | 'video' | 'sound' | 'pdf' | 'other';

const ENDINGS: Readonly<Record<Exclude<What, 'other'>, string>> = {
  picture: 'png jpg jpeg gif webp avif svg heic bmp ico',
  page: 'md markdown',
  plain: 'txt text log csv tsv srt vtt',
  code: 'rs ts tsx js jsx mjs cjs py go rb php java kt swift c h cpp hpp cc cs m mm lua sql sh bash zsh fish ps1 toml json jsonc yaml yml xml html htm css scss less vue svelte dart zig nim ex exs erl hs ml clj scala r jl pl tex gradle properties ini conf cfg env lock diff patch graphql proto tf nix',
  video: 'mp4 mov webm m4v mkv',
  sound: 'mp3 wav m4a aac flac ogg opus',
  pdf: 'pdf',
};
const BY_ENDING = new Map(Object.entries(ENDINGS).flatMap(([what, all]) => all.split(' ').map((ending) => [ending, what as What] as const)));
const NAMES: Readonly<Record<string, What>> = { dockerfile: 'code', makefile: 'code', license: 'plain', copying: 'plain', authors: 'plain', codeowners: 'plain', '.gitignore': 'code', '.gitattributes': 'code', '.editorconfig': 'code', '.dockerignore': 'code', '.env': 'code' };

export function whatIs(name: string): What {
  const dot = name.lastIndexOf('.');
  return NAMES[name.toLowerCase()] ?? (dot > 0 ? BY_ENDING.get(name.slice(dot + 1).toLowerCase()) : undefined) ?? 'other';
}
export const isText = (what: What): what is 'page' | 'code' | 'plain' => what === 'page' || what === 'code' || what === 'plain';
