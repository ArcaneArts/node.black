// Makes src/generated.ts from the list of operations in `nbk-core`:
//   cargo run -q -p nbk-core --example catalog | node packages/client/tools/generate.ts
// With --check it changes nothing, and fails if the file is out of date.

import { readFileSync, writeFileSync } from 'node:fs';

interface Schema {
  $ref?: string;
  type?: string | string[];
  description?: string;
  properties?: Record<string, Schema>;
  required?: string[];
  items?: Schema;
  prefixItems?: Schema[];
  additionalProperties?: boolean | Schema;
  anyOf?: Schema[];
  oneOf?: Schema[];
  enum?: (string | number | boolean | null)[];
  const?: string | number | boolean;
}
interface Catalog {
  operations: { id: string; about: string; does: string; needs: unknown; body: string; input: Schema; answer: Schema }[];
  $defs: Record<string, Schema>;
}

/** Names that already mean something else in TypeScript. */
const NAMES: Record<string, string> = { Blob: 'StoredBlob', Error: 'Wrong', Record: 'NodeRecord', Records: 'NodeRecords' };
/** Text with a form of its own. */
const TEXT: Record<string, string> = { Ref: '`node:${string}`' };

const nameOf = (name: string) => NAMES[name] ?? name;
const key = (name: string) => (/^[A-Za-z_]\w*$/.test(name) ? name : JSON.stringify(name));

function about(text: string | undefined, indent: string): string {
  if (!text) return '';
  // Links in Rust's docs lead nowhere here.
  const lines = text.replace(/\[`?([^\]`]+)`?\](?:\([^)]*\))?/g, '`$1`').replace(/\*\//g, '* /').split('\n');
  return lines.length === 1 ? `${indent}/** ${lines[0]} */\n` : `${indent}/**\n${lines.map((line) => `${indent} * ${line}`.trimEnd()).join('\n')}\n${indent} */\n`;
}

function typeOf(schema: Schema, indent = ''): string {
  if (schema.$ref) return nameOf(schema.$ref.replace('#/$defs/', ''));
  if (schema.const !== undefined) return JSON.stringify(schema.const);
  if (schema.enum) return schema.enum.map((one) => JSON.stringify(one)).join(' | ');
  const several = schema.oneOf ?? schema.anyOf;
  if (several) return [...new Set(several.map((one) => typeOf(one, indent)))].join(' | ');
  const types = [schema.type ?? []].flat();
  if (types.length > 1) return types.map((type) => typeOf({ ...schema, type }, indent)).join(' | ');
  switch (types[0]) {
    case 'string': return 'string';
    case 'integer':
    case 'number': return 'number';
    case 'boolean': return 'boolean';
    case 'null': return 'null';
    case 'array': {
      if (schema.prefixItems) return `[${schema.prefixItems.map((one) => typeOf(one, indent)).join(', ')}]`;
      const inner = schema.items ? typeOf(schema.items, indent) : 'unknown';
      return /[|{]/.test(inner) ? `(${inner})[]` : `${inner}[]`;
    }
    case 'object': return objectOf(schema, indent);
    // Any JSON.
    default: return 'unknown';
  }
}

function objectOf(schema: Schema, indent: string): string {
  const fields = Object.entries(schema.properties ?? {});
  if (fields.length === 0) {
    const values = typeof schema.additionalProperties === 'object' ? typeOf(schema.additionalProperties, indent) : 'unknown';
    return schema.additionalProperties === undefined || schema.additionalProperties === false ? '{ [none: string]: never }' : `{ [name: string]: ${values} }`;
  }
  const inner = `${indent}  `;
  const lines = fields.map(([name, field]) => {
    const needed = schema.required?.includes(name);
    return `${about(field.description, inner)}${inner}${key(name)}${needed ? '' : '?'}: ${typeOf(field, inner)}${needed ? '' : ' | undefined'};\n`;
  });
  return `{\n${lines.join('')}${indent}}`;
}

const { operations, $defs } = JSON.parse(readFileSync(0, 'utf8')) as Catalog;
const types = Object.entries($defs).sort(([a], [b]) => nameOf(a).localeCompare(nameOf(b))).map(([name, schema]) => `${about(schema.description, '')}export type ${nameOf(name)} = ${TEXT[name] ?? typeOf(schema)};\n`);

const out = `// Made from the list of operations in nbk-core by tools/generate.ts. Do not
// change it by hand.

${types.join('\n')}
/** Every operation, with what it takes and what it answers. */
export interface Operations {
${operations.map((one) => `${about(one.about, '  ')}  ${key(one.id)}: {\n    input: ${typeOf(one.input, '    ')};\n    answer: ${typeOf(one.answer, '    ')};\n  };\n`).join('')}}

export type OpId = keyof Operations;
export type Input<O extends OpId> = Operations[O]['input'];
export type Answer<O extends OpId> = Operations[O]['answer'];

/** Whether each one only looks, and what travels next to it. */
export const OPERATIONS = {
${operations.map((one) => `  ${key(one.id)}: { does: '${one.does}', body: '${one.body}' },\n`).join('')}} as const satisfies { [O in OpId]: { does: 'looks' | 'changes'; body: 'none' | 'bytes_in' | 'bytes_out' | 'events' } };
`;

const file = new URL('../src/generated.ts', import.meta.url);
if (process.argv.includes('--check')) {
  if (readFileSync(file, 'utf8') !== out) {
    console.error('src/generated.ts is out of date. Make it again with tools/generate.ts.');
    process.exitCode = 1;
  }
} else {
  writeFileSync(file, out);
  console.log(`${operations.length} operations and ${types.length} types`);
}
