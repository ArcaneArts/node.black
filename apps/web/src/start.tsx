// The app on the server it came from.

import { Start } from '@node-black/app';
import { httpWire, signIn } from '@node-black/client';
import { DRIVERS } from './drivers.ts';

const wire = httpWire();
const auth = signIn();
export default () => <Start wire={wire} auth={auth} drivers={DRIVERS} />;
