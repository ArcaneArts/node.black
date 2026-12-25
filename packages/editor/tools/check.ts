// Uses the editor the way a person would, in the engines of Chrome and Safari.
//   pnpm check                    everything, in Chromium
//   pnpm check webkit             everything, in WebKit
//   pnpm check chromium webkit    in both
//   pnpm check table undo         only the checks with these words in their name

import { CODE_CHECKS } from './check-code.ts';
import { PAGE_CHECKS } from './check-page.ts';
import { PHONE_CHECKS } from './check-phone.ts';
import { RICH_CHECKS } from './check-rich.ts';
import { SMALL_CHECKS } from './check-small.ts';
import { TALK_CHECKS } from './check-talks.ts';
import { BROWSERS, DESKTOP, few, PHONE, start } from './site.ts';

const words = process.argv.slice(2).filter((one) => one !== '--');
const named = words.filter((one) => one in BROWSERS);
const names = named.length > 0 ? named : ['chromium'];
const only = words.filter((one) => !(one in BROWSERS));
const checks = [...PAGE_CHECKS, ...TALK_CHECKS, ...PHONE_CHECKS, ...RICH_CHECKS, ...SMALL_CHECKS, ...CODE_CHECKS].filter(({ name }) => only.length === 0 || only.some((word) => name.includes(word)));
const jobs = names.flatMap((browser) => checks.filter((check) => !check.only || check.only === browser).map((check) => ({ browser, check })));

const site = await start(names);
let failed = 0;
await few(jobs, 5, async ({ browser, check }) => {
  const wrong: string[] = [];
  try {
    const page = await site.open(browser, check.at, check.phone ? PHONE : DESKTOP, wrong, check.slow);
    // Long, for a slow machine without a graphics card. Nothing waits this long.
    page.setDefaultTimeout(20_000);
    await check.run(page);
    await page.context().close();
  } catch (e) {
    wrong.push(e instanceof Error ? e.message : String(e));
  }
  if (wrong.length > 0) failed += 1;
  console.log(`${wrong.length > 0 ? 'FAIL' : ' ok '} ${browser}: ${check.name}${wrong.map((one) => `\n     ${one}`).join('')}`);
});
await site.close();
console.log(`${jobs.length - failed} of ${jobs.length} work`);
if (failed > 0) process.exitCode = 1;
