// How good a connection is, without a connection: a stand-in counts what arrives.

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { load } from './load.ts';

const { Mesh } = await load<typeof import('../src/call/mesh.ts')>('/src/call/mesh.ts');

/** Everything an `RTCPeerConnection` is asked for before it is connected. */
class StandIn {
  static last: StandIn;
  connectionState = 'new';
  signalingState = 'stable';
  localDescription = { type: 'offer', sdp: '' };
  counts = { packetsLost: 0, packetsReceived: 0, late: 0.05 };
  onconnectionstatechange = () => {};
  constructor() { StandIn.last = this; }
  addTransceiver() { return { sender: { replaceTrack: async () => {} } }; }
  getTransceivers() { return []; }
  async createOffer() { return this.localDescription; }
  async setLocalDescription() {}
  async getStats() {
    const { late, ...sound } = this.counts;
    return new Map<string, unknown>([['a', { type: 'inbound-rtp', kind: 'audio', ...sound }], ['b', { type: 'candidate-pair', nominated: true, state: 'succeeded', currentRoundTripTime: late }]]);
  }
  close() {}
}

test('a line is bad after two bad looks, and good after one good one', async (t) => {
  Object.assign(globalThis, { RTCPeerConnection: StandIn, MediaStream: class {} });
  t.mock.timers.enable({ apis: ['setInterval', 'setTimeout', 'Date'] });
  const mesh = new Mesh({ me: 'a', tell: () => {}, changed: () => {}, config: () => ({}) });
  t.after(() => mesh.close());
  mesh.sync(['b']);
  mesh.hear('b', { is: 'hello' });
  const settle = async () => { for (let i = 0; i < 20; i++) await Promise.resolve(); };
  await settle();
  const line = StandIn.last;
  line.connectionState = 'connected';
  line.onconnectionstatechange();
  /** Three seconds in which this much of 150 packets is lost. */
  const look = async (lost: number, late = 0.05) => {
    line.counts = { packetsLost: line.counts.packetsLost + lost, packetsReceived: line.counts.packetsReceived + 150 - lost, late };
    for (let i = 0; i < 3; i++) t.mock.timers.tick(1000);
    await settle();
    return mesh.get('b')?.link;
  };
  assert.equal(await look(0), 'there');
  assert.equal(await look(5), 'there', 'a few are always lost');
  assert.equal(await look(40), 'there', 'one hiccup');
  assert.equal(await look(40), 'weak');
  assert.equal(await look(0), 'there');
  assert.equal(await look(0, 1.5), 'there');
  assert.equal(await look(0, 1.5), 'weak', 'it takes too long there and back');
  line.connectionState = 'disconnected';
  line.onconnectionstatechange();
  assert.equal(mesh.get('b')?.link, 'coming');
});
