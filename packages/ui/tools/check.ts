// Uses the components the way a person would, and says what does not work.
//   pnpm check            everything
//   pnpm check board      only checks with this in their name

import { CHECKS } from './checks.ts';
import { start } from './site.ts';
import { runChecks } from './try.ts';

await runChecks(CHECKS, await start());
