// Uses each screen the way a person would, and says what does not work.
//   pnpm check          every screen
//   pnpm check tree     one of them

import { FILE_CHECKS } from '../src/screens/file/check.ts';
import { SHARING_CHECKS } from '../src/screens/sharing/check.ts';
import { TREE_CHECKS } from '../src/screens/tree/check.ts';
import { USER_CHECKS } from '../src/screens/user/check.ts';
import { few, start } from './site.ts';
import type { Check } from './try.ts';

const SCREENS: Record<string, Check[]> = { tree: TREE_CHECKS, file: FILE_CHECKS, sharing: SHARING_CHECKS, user: USER_CHECKS };

const only = process.argv.slice(2).filter((one) => one !== '--');
const checks = Object.entries(SCREENS)
  .filter(([name]) => only.length === 0 || only.includes(name))
  .flatMap(([name, all]) => all.map((check) => ({ ...check, name: `${name}: ${check.name}` })));

const site = await start();
let failed = 0;
const run = async (check: Check) => {
  const wrong: string[] = [];
  let said: string | void = undefined;
  try {
    const page = await site.open(check.at, check.on, wrong);
    page.setDefaultTimeout(5000);
    said = await check.run(page);
    await page.context().close();
  } catch (e) {
    wrong.push(e instanceof Error ? e.message : String(e));
  }
  if (wrong.length > 0) failed += 1;
  console.log(`${wrong.length > 0 ? 'FAIL' : ' ok '} ${check.name}${said ? ` (${said})` : ''}${wrong.map((one) => `\n     ${one}`).join('')}`);
};
// Measurements run alone, so nothing else slows them down.
await few(checks.filter((one) => !one.alone), 4, run);
for (const check of checks.filter((one) => one.alone)) await run(check);
await site.close();
console.log(`${checks.length - failed} of ${checks.length} work`);
if (failed > 0) process.exitCode = 1;
