// Uses the components the way a person would, and says what does not work.
//   pnpm check            everything
//   pnpm check board      only checks with this in their name

import { CHECKS } from './checks.ts';
import { start } from './site.ts';
import type { Check } from './try.ts';

const only = process.argv.slice(2).filter((one) => one !== '--');
const checks = CHECKS.filter((one) => only.length === 0 || only.some((word) => one.name.includes(word)));
const site = await start();
let failed = 0;
const run = async (check: Check) => {
  const wrong: string[] = [];
  let said: string | void = undefined;
  try {
    const page = await site.open(check.at, check.on, wrong);
    page.setDefaultTimeout(6000);
    said = await check.run(page);
    await page.context().close();
  } catch (e) {
    wrong.push(e instanceof Error ? (e.message.split('\n').slice(0, 6).join('\n     ')) : String(e));
  }
  if (wrong.length > 0) failed += 1;
  console.log(`${wrong.length > 0 ? 'FAIL' : ' ok '} ${check.name}${said ? ` (${said})` : ''}${wrong.map((one) => `\n     ${one}`).join('')}`);
};
const queue = checks.filter((one) => !one.alone);
await Promise.all(Array.from({ length: 4 }, async () => {
  for (let check = queue.shift(); check; check = queue.shift()) await run(check);
}));
for (const check of checks.filter((one) => one.alone)) await run(check);
await site.close();
console.log(`${checks.length - failed} of ${checks.length} work`);
if (failed > 0) process.exitCode = 1;
