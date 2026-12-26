// The app on the server it came from.

import { Start } from '@node-black/app';
import { httpWire, signIn } from '@node-black/client';
import { DRIVERS } from './drivers.ts';

const wire = httpWire();
const auth = signIn();
/** Nobody is told what changes there, so nothing is asked for that. */
const linkWire = (link: string) => ({ ...httpWire({ base: `/open/${encodeURIComponent(link)}`, whole: true }), watch: () => () => {} });
export default () => <Start wire={wire} auth={auth} drivers={DRIVERS} linkWire={linkWire} />;
