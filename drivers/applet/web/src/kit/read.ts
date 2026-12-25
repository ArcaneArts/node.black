// Reads the file of an app: the places it uses, and its code as plain
// JavaScript. Nothing in it runs here. Whoever calls this may be the page of
// node.black itself, so it only ever looks at the text.

import { type Node, Parser } from 'acorn';
import jsx from 'acorn-jsx';
import { NAMES, PARTS } from './parts.ts';

/** A place an app wants to use, as it is written in the file. */
export interface Use {
  /** What the code calls it. */
  name: string;
  /** A path or a ref. */
  at: string;
  may: 'read' | 'write';
}

/** What is wrong with a file, in words that help to repair it. */
export class Wrong extends Error {
  readonly line: number | undefined;
  constructor(why: string, line?: number) {
    super(line === undefined ? why : `Line ${line}: ${why}`);
    this.line = line;
  }
}

export interface App {
  uses: readonly Use[];
  /** The body of a function that gets everything in `NAMES` and returns the
   * component. Its lines are the lines of the file. */
  code: string;
}

/** Longer than anybody reads, and an app is read by whoever wonders about it. */
export const LONGEST = 200_000;
const MOST_USES = 12;

type Any = Node & Record<string, any>;
const Reader = Parser.extend(jsx() as never);

/** What people write out of habit, and what it is called here. */
const HABITS: Readonly<Record<string, string>> = {
  a: 'Act, because an app has no links', b: 'Strong', button: 'Act', div: 'Section or Beside', em: 'Strong', form: 'Form', h1: 'Headline', h2: 'Section with a title', h3: 'Section with a title', img: 'nothing, because an app has no pictures',
  input: 'Form', label: 'Form', li: 'List', ol: 'List', p: 'Text', select: 'OneOf', span: 'Text', strong: 'Strong', style: 'nothing, because the look is not chosen by apps', table: 'List with columns', textarea: 'Form', ul: 'List',
  Button: 'Act', Card: 'Section', Modal: 'Dialog', Input: 'Form', Select: 'OneOf', Table: 'List with columns', Badge: 'Tag', Title: 'Headline', Heading: 'Headline', Browse: 'List', Spinner: 'Loading', Empty: 'Nothing', Link: 'Act, because an app has no links', Screen: 'nothing around it. Return what is on the page',
};

export function readApp(text: string): App {
  if (text.length > LONGEST) throw new Wrong(`The file is longer than ${LONGEST.toLocaleString('en')} characters.`);
  let tree: Any;
  try {
    tree = Reader.parse(text, { ecmaVersion: 'latest', sourceType: 'module', locations: true, onToken: (token) => {
      // Where the code runs, this begins a comment, and here it does not. So what is
      // read here would be something else than what runs, also where the app ends.
      if (token.type.label === '</>/<=/>=' && text.startsWith('<!--', token.start)) throw new Wrong('Write a space after the <, as in a < !--b.', token.loc?.start.line);
    } }) as Any;
  } catch (e) {
    if (e instanceof Wrong) throw e;
    const at = (e as { loc?: { line: number } }).loc;
    throw new Wrong((e as Error).message.replace(/ \(\d+:\d+\)$/, ''), at?.line);
  }
  return new Reading(text, tree).app();
}

const lineOf = (node: Any): number => (node['loc'] as { start: { line: number } }).start.line;
const endOf = (node: Any): number => (node['loc'] as { end: { line: number } }).end.line;

class Reading {
  readonly #text: string;
  readonly #tree: Any;
  readonly #declared = new Set<string>();
  #uses: Use[] = [];
  #main = false;

  constructor(text: string, tree: Any) {
    this.#text = text;
    this.#tree = tree;
  }

  app(): App {
    walk(this.#tree, (node) => this.#look(node));
    const out = new Out();
    for (const one of this.#tree['body'] as Any[]) this.#top(one, out);
    if (!this.#main) throw new Wrong('Nothing is exported. End with: export default function App() { return <Text>Hello</Text>; }');
    out.put('\nreturn $app;');
    return { uses: this.#uses, code: out.text };
  }

  /** Remembers every name the file gives to something, and refuses what cannot
   * work in here, so that it is said now and not when somebody opens it. */
  #look(node: Any): void {
    switch (node.type) {
      case 'VariableDeclarator': names(node['id'], this.#declared); break;
      case 'FunctionDeclaration': case 'FunctionExpression': case 'ArrowFunctionExpression': case 'ClassDeclaration':
        if (node['id']) names(node['id'], this.#declared);
        for (const one of (node['params'] ?? []) as Any[]) names(one, this.#declared);
        break;
      case 'CatchClause': if (node['param']) names(node['param'], this.#declared); break;
      case 'ImportExpression': throw new Wrong('Nothing can be loaded in an app. Everything there is has a name already.', lineOf(node));
      case 'MetaProperty': if (node['meta'].name === 'import') throw new Wrong('There is no import.meta in an app.', lineOf(node)); break;
      default:
    }
  }

  #top(node: Any, out: Out): void {
    out.to(lineOf(node));
    switch (node.type) {
      case 'ImportDeclaration': return this.#import(node, out);
      case 'ExportAllDeclaration': throw new Wrong('There is nothing to export from. An app is one file.', lineOf(node));
      case 'ExportDefaultDeclaration': {
        const it = node['declaration'] as Any;
        this.#main = true;
        if ((it.type === 'FunctionDeclaration' || it.type === 'ClassDeclaration') && it['id']) {
          this.#code(it, out);
          out.put(`; const $app = ${it['id'].name};`);
        } else {
          out.put('const $app = (');
          this.#code(it, out);
          out.put(');');
        }
        return;
      }
      case 'ExportNamedDeclaration': {
        const it = node['declaration'] as Any | null;
        if (!it) return;
        this.#declaration(it);
        return this.#code(it, out);
      }
      default:
        this.#declaration(node);
        this.#code(node, out);
    }
  }

  /** Everything is there without importing it. Whoever does it anyway gets the
   * same thing. */
  #import(node: Any, out: Out): void {
    for (const one of node['specifiers'] as Any[]) {
      const local = one['local'].name as string;
      if (one.type !== 'ImportSpecifier') {
        if (local === 'React' && one.type !== 'ImportSpecifier') continue;
        throw new Wrong(`There is nothing to import. Take away the line with ${String(node['source'].value)}.`, lineOf(node));
      }
      const name = (one['imported'].name ?? one['imported'].value) as string;
      if (!NAMES.includes(name)) throw new Wrong(`There is no ${name} in an app.${habit(name)}`, lineOf(node));
      if (local !== name) {
        this.#declared.add(local);
        out.put(`const ${local} = ${name};`);
      }
    }
  }

  #declaration(node: Any): void {
    if (node.type !== 'VariableDeclaration') return;
    for (const one of node['declarations'] as Any[]) {
      if (one['id'].name !== 'uses') continue;
      if (!one['init']) throw new Wrong('`uses` has to say which places the app uses.', lineOf(one));
      this.#uses = usesOf(plain(one['init']), lineOf(one));
    }
  }

  /** The text of something, with JSX in it turned into calls. */
  #code(node: Any, out: Out): void {
    let at = node.start;
    const jsxIn: Any[] = [];
    walk(node, (one) => {
      if (one.type !== 'JSXElement' && one.type !== 'JSXFragment') return true;
      jsxIn.push(one);
      return false;
    });
    for (const one of jsxIn) {
      out.put(this.#text.slice(at, one.start));
      this.#element(one, out);
      at = one.end;
    }
    out.put(this.#text.slice(at, node.end));
  }

  #element(node: Any, out: Out): void {
    if (node.type === 'JSXFragment') {
      out.put('$h(Fragment, null');
    } else {
      const open = node['openingElement'] as Any;
      out.put(`$h(${this.#tag(open['name'])}, `);
      this.#attributes(open['attributes'] as Any[], out);
    }
    for (const child of node['children'] as Any[]) {
      if (child.type === 'JSXText') {
        const text = textOf(child['value'] as string);
        if (text !== '') out.put(`, ${JSON.stringify(text)}`);
        continue;
      }
      if (child.type === 'JSXExpressionContainer' && child['expression'].type === 'JSXEmptyExpression') continue;
      out.put(', ');
      out.to(lineOf(child));
      if (child.type === 'JSXExpressionContainer') this.#inBraces(child['expression'], out);
      else if (child.type === 'JSXSpreadChild') { out.put('...('); this.#code(child['expression'], out); out.put(')'); }
      else this.#element(child, out);
    }
    out.to(endOf(node));
    out.put(')');
  }

  #inBraces(node: Any, out: Out): void {
    out.put('(');
    this.#code(node, out);
    out.put(')');
  }

  #tag(name: Any): string {
    if (name.type !== 'JSXIdentifier') throw new Wrong('Write the name of a component without a dot in it.', lineOf(name));
    const tag = name['name'] as string;
    if (this.#declared.has(tag) && /^[A-Z_$]/.test(tag)) return tag;
    if (tag in PARTS || tag === 'Fragment') return tag;
    throw new Wrong(`There is no <${tag}>.${habit(tag)}`, lineOf(name));
  }

  #attributes(all: Any[], out: Out): void {
    if (all.length === 0) return out.put('null');
    out.put('{ ');
    for (const one of all) {
      out.to(lineOf(one));
      if (one.type === 'JSXSpreadAttribute') {
        out.put('...(');
        this.#code(one['argument'], out);
        out.put('), ');
        continue;
      }
      if (one['name'].type !== 'JSXIdentifier') throw new Wrong('A name with a colon in it means nothing here.', lineOf(one));
      out.put(`${JSON.stringify(one['name'].name)}: `);
      const value = one['value'] as Any | null;
      if (!value) out.put('true');
      else if (value.type === 'Literal') out.put(JSON.stringify(value['value']));
      else if (value.type === 'JSXExpressionContainer') this.#inBraces(value['expression'], out);
      else this.#element(value, out);
      out.put(', ');
    }
    out.put('}');
  }
}

const habit = (name: string): string => (Object.hasOwn(HABITS, name) ? ` Use ${HABITS[name]}.` : ` There are ${Object.keys(PARTS).join(', ')}.`);

/** Code on its way out, on the lines it had in the file. */
class Out {
  text = '';
  #line = 1;
  put(text: string): void {
    this.text += text;
    for (const letter of text) if (letter === '\n') this.#line += 1;
  }
  to(line: number): void {
    if (line > this.#line) this.put('\n'.repeat(line - this.#line));
  }
}

/** Goes through everything below a node. `visit` says false to stay out. */
function walk(node: Any, visit: (node: Any) => boolean | void): void {
  if (visit(node) === false) return;
  for (const key of Object.keys(node)) {
    if (key === 'loc') continue;
    const value = node[key] as unknown;
    if (Array.isArray(value)) value.forEach((one) => isNode(one) && walk(one, visit));
    else if (isNode(value)) walk(value, visit);
  }
}
const isNode = (value: unknown): value is Any => typeof value === 'object' && value !== null && typeof (value as { type?: unknown }).type === 'string';

/** The names in a pattern, such as `{ a, b: [c] }`. */
function names(node: Any, into: Set<string>): void {
  switch (node.type) {
    case 'Identifier': into.add(node['name'] as string); break;
    case 'ObjectPattern': for (const one of node['properties'] as Any[]) names((one['value'] ?? one['argument']) as Any, into); break;
    case 'ArrayPattern': for (const one of node['elements'] as (Any | null)[]) if (one) names(one, into); break;
    case 'AssignmentPattern': names(node['left'] as Any, into); break;
    case 'RestElement': names(node['argument'] as Any, into); break;
    default:
  }
}

/** The value of something that is written out in full. It is read and never
 * run, because it decides what somebody is asked to agree to. */
function plain(node: Any): unknown {
  switch (node.type) {
    case 'Literal': if (!('regex' in node) && !('bigint' in node)) return node['value']; break;
    case 'TemplateLiteral': if (node['expressions'].length === 0) return node['quasis'][0].value.cooked; break;
    case 'ObjectExpression': return new Map((node['properties'] as Any[]).map((one) => {
      if (one.type !== 'Property' || one['computed'] || one['kind'] !== 'init' || one['method'] || one['shorthand']) throw new Wrong('Write `uses` out in full, without anything worked out.', lineOf(one));
      return [String(one['key'].name ?? one['key'].value), plain(one['value'])];
    }));
    default:
  }
  throw new Wrong('Write `uses` out in full, without anything worked out.', lineOf(node));
}

const EXAMPLE = "export const uses = { boats: { at: '/workshop/Boats', may: 'write' } };";

function usesOf(value: unknown, line: number): Use[] {
  if (!(value instanceof Map)) throw new Wrong(`\`uses\` has to look like this: ${EXAMPLE}`, line);
  if (value.size > MOST_USES) throw new Wrong(`An app can use ${MOST_USES} places at most.`, line);
  return [...value].map(([name, one]: [string, unknown]) => {
    if (!/^[A-Za-z_]\w{0,40}$/.test(name)) throw new Wrong(`${JSON.stringify(name)} is no name for a place. Use letters.`, line);
    const [at, may] = one instanceof Map ? [one.get('at'), one.get('may') ?? 'read'] : [undefined, undefined];
    if (typeof at !== 'string' || !/^(?:\/.|node:[a-z0-9_-]+$)/.test(at)) throw new Wrong(`\`at\` of ${name} has to be a path or a ref, as in ${EXAMPLE}`, line);
    if (may !== 'read' && may !== 'write') throw new Wrong(`\`may\` of ${name} is 'read' or 'write'.`, line);
    const more = [...(one as Map<string, unknown>).keys()].find((key) => key !== 'at' && key !== 'may');
    if (more !== undefined) throw new Wrong(`${name} has \`${more}\`, which means nothing here. There are \`at\` and \`may\`.`, line);
    return { name, at, may };
  });
}

/** Text between tags, the way React reads it: lines are joined with one space,
 * and what is only there to make the file look nice is left out. */
function textOf(text: string): string {
  const lines = text.split(/\r\n|\n|\r/);
  const last = lines.findLastIndex((line) => /[^ \t]/.test(line));
  return lines.map((line, i) => {
    let out = line.replace(/\t/g, ' ');
    if (i !== 0) out = out.replace(/^ +/, '');
    if (i !== lines.length - 1) out = out.replace(/ +$/, '');
    return out && i < last ? `${out} ` : out;
  }).join('');
}
