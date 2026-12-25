// Reads every screen and refuses what only components may do: raw HTML, class
// names, styles, colors, pixels and style sheets. Says which component does the
// job instead. Also `location.origin`, because in an app for a phone the page has
// another address than the server.
//   pnpm lint              every screen in the repository
//   pnpm lint drivers/mail only files with this in their path
//
// Inside a <Canvas reason="…"> anything goes. A part of one that stands in a
// function of its own says so right above it: `// inside a canvas: small maps`.
// All of them are listed, so each stays a decision somebody made.

import { globSync, readFileSync } from 'node:fs';
import { parseSync } from 'vite';

const ROOT = new URL('../../../', import.meta.url).pathname;
/** Everything that is made of screens. The components themselves are not. */
const SCREENS = ['packages/app/{index.ts,src/**/*.{ts,tsx}}', 'packages/users/{index.ts,src/**/*.{ts,tsx}}', 'drivers/*/web/{index.ts,src/**/*.{ts,tsx}}', 'apps/web/src/**/*.{ts,tsx}', 'packages/ui/workbench/screens/briefs.tsx'];

const INSTEAD: Readonly<Record<string, string>> = {
  a: 'Go, or `to` on a row', button: 'Act', input: 'Form, Find or Switch', textarea: 'Compose, or a Form field with `long`', select: 'PickOne or OneOf', form: 'Form', label: 'Form',
  div: 'Section, Beside or Split', section: 'Section', header: 'Section with a title', main: 'Screen', aside: 'the `panel` of a Screen', nav: 'Tabs', dialog: 'Dialog',
  p: 'Text', span: 'Text', small: 'Text with `quiet small`', b: 'Strong', strong: 'Strong', em: 'Strong', code: 'Code', pre: 'Look with `as: \'code\'`', mark: 'Mark', h1: 'the title of a Screen', h2: 'Section or Heading', h3: 'Section with `quiet`',
  ul: 'List or Browse', ol: 'List or Browse', li: 'List or Browse', table: 'Browse with columns', dl: 'Facts', img: 'Picture, Look or a `picture` on a row', svg: 'an icon from lucide-react', video: 'a Canvas', audio: 'a Canvas', canvas: 'a Canvas', iframe: 'a Canvas', time: 'Ago', progress: 'a Status with `progress`', hr: 'nothing: space separates things', br: 'two Texts',
};
const COLOR = /(?:^|[\s(,:])#(?:[0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})\b(?![\w/-])|\b(?:rgba?|hsla?|oklch|oklab|light-dark|color-mix)\(/i;
const PIXELS = /(?:^|[\s(,:])-?\d+(?:\.\d+)?(?:px|rem|em|vh|vw|dvh)\b/;

interface Node {
  type: string;
  start: number;
  end: number;
  [more: string]: unknown;
}
export interface Finding {
  file: string;
  line: number;
  says: string;
}
export interface Drawn {
  file: string;
  line: number;
  reason: string;
}

const isNode = (it: unknown): it is Node => typeof it === 'object' && it !== null && typeof (it as Node).type === 'string';
const nameOf = (it: unknown): string => (isNode(it) && it.type === 'JSXIdentifier' ? String(it.name) : '');

/** What is wrong in one file, and the canvases in it. */
export function lint(file: string, text: string): { wrong: Finding[]; canvases: Drawn[] } {
  const wrong: Finding[] = [];
  const canvases: Drawn[] = [];
  const { program, comments, errors } = parseSync(file, text) as unknown as { program: Node; comments: { value: string; end: number }[]; errors: { message: string }[] };
  if (errors.length > 0) throw new Error(`${file}: ${errors[0]?.message}`);
  const lineAt = (at: number) => text.slice(0, at).split('\n').length;
  const say = (at: number, says: string) => wrong.push({ file, line: lineAt(at), says });
  // A function right under the comment belongs to a canvas somewhere else.
  const free = new Set<number>();
  for (const one of comments) {
    const reason = /^\s*inside a canvas:\s*(.+)$/.exec(one.value)?.[1];
    if (!reason) continue;
    const next = one.end + (/^\s*/.exec(text.slice(one.end))?.[0].length ?? 0);
    free.add(next);
    canvases.push({ file, line: lineAt(one.end), reason });
  }
  const sheets: Node[] = [];
  const walk = (it: unknown, inside: boolean): void => {
    if (Array.isArray(it)) return it.forEach((one) => walk(one, inside));
    if (!isNode(it)) return;
    let within = inside || free.has(it.start);
    if (it.type === 'ImportDeclaration' && String((it.source as Node | undefined)?.value).endsWith('.css')) sheets.push(it);
    if (it.type === 'JSXElement') {
      const opening = it.openingElement as Node;
      const name = nameOf(opening.name);
      const attributes = (opening.attributes as Node[]).filter((one) => one.type === 'JSXAttribute');
      const value = (id: string) => ((attributes.find((one) => nameOf(one.name) === id)?.value as Node | undefined)?.value as string | undefined);
      if (name === 'Canvas') {
        canvases.push({ file, line: lineAt(it.start), reason: value('reason') ?? 'worked out while running' });
        within = true;
      } else if (/^[a-z]/.test(name) && !within) say(it.start, `<${name}> is not for screens. Use ${INSTEAD[name] ?? 'a component from @node-black/ui'}.`);
      if (!within) {
        for (const one of attributes) if (['className', 'style'].includes(nameOf(one.name))) say(one.start, `\`${nameOf(one.name)}\` is not for screens. Components decide how things look. If one looks wrong, fix it in packages/ui.`);
      }
    }
    if (!within && it.type === 'MemberExpression' && String((it.object as Node).name) === 'location' && String((it.property as Node).name) === 'origin' && !file.startsWith('packages/app/')) {
      say(it.start, '`location.origin` is not where the server is in an app for a phone. Use `useLinks()` from @node-black/app.');
    }
    if (!within && (it.type === 'Literal' || it.type === 'TemplateElement')) {
      const words = it.type === 'Literal' ? it.value : (it.value as { cooked?: string } | undefined)?.cooked;
      if (typeof words === 'string') {
        if (COLOR.test(words)) say(it.start, `A color is not for screens: ${JSON.stringify(words.slice(0, 40))}. Use a \`tone\`, or a \`tint\` for content.`);
        else if (PIXELS.test(words)) say(it.start, `A size is not for screens: ${JSON.stringify(words.slice(0, 40))}. Components decide about space.`);
      }
    }
    for (const [key, value] of Object.entries(it)) if (key !== 'type' && typeof value === 'object') walk(value, within);
  };
  walk(program, false);
  if (canvases.length === 0) for (const one of sheets) say(one.start, 'A style sheet is not for screens. Only a file with a Canvas may bring one.');
  return { wrong, canvases };
}

if (import.meta.main) {
  const only = process.argv.slice(2).filter((one) => one !== '--');
  const files = globSync(SCREENS, { cwd: ROOT, exclude: (one) => one.includes('node_modules') }).filter((one) => only.length === 0 || only.some((part) => one.includes(part))).toSorted();
  if (files.length === 0) throw new Error('no screens were found');
  const all = files.map((file) => lint(file, readFileSync(`${ROOT}${file}`, 'utf8')));
  const canvases = all.flatMap((one) => one.canvases);
  const wrong = all.flatMap((one) => one.wrong);
  console.log(`${files.length} files with screens. ${canvases.length} canvases, where a component would not do:`);
  for (const one of canvases) console.log(`  ${one.file}:${one.line}  ${one.reason}`);
  for (const one of wrong) console.error(`${one.file}:${one.line}  ${one.says}`);
  if (wrong.length > 0) {
    console.error(`${wrong.length} to fix. What to use instead: packages/ui/README.md`);
    process.exitCode = 1;
  }
}
