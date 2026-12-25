// The app on the server it came from.

import { httpAuth, Start } from '@node-black/app';
import { httpWire } from '@node-black/client';
import { DRIVERS } from './drivers.ts';

const wire = httpWire();
const auth = httpAuth();
export default () => <Start wire={wire} auth={auth} drivers={DRIVERS} />;
