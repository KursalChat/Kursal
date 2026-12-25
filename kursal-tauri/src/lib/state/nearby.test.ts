import { beforeEach, describe, expect, it } from 'vitest';
import type { NearbyPeerResponse } from '#lib/types.js';
import { nearbyState } from './nearby.svelte';

const peer = (peerId: string, origin: NearbyPeerResponse['origin'] = 'mDNS') => ({
  peerId,
  sessionName: `name-${peerId}`,
  origin,
});
const shown = () => nearbyState.peers.map((p) => p.peerId);

describe('nearbyState', () => {
  beforeEach(() => nearbyState.reset());

  it('keeps shown peers in place and adds new ones at the end', () => {
    nearbyState.setPeers([peer('a'), peer('b'), peer('c')]);
    nearbyState.setPeers([peer('d'), peer('c'), peer('a'), peer('b')]);
    expect(shown()).toEqual(['a', 'b', 'c', 'd']);

    nearbyState.setPeers([peer('c'), peer('d'), peer('a')]);
    expect(shown()).toEqual(['a', 'c', 'd']);
  });

  it('only counts requests from someone else', () => {
    nearbyState.addPendingRequest('a', 'name-a');
    expect(nearbyState.hasOtherRequest('a')).toBe(false);

    nearbyState.addPendingRequest('b', 'name-b');
    expect(nearbyState.hasOtherRequest('a')).toBe(true);

    nearbyState.removePendingRequest('b');
    nearbyState.setConnecting('c', true);
    expect(nearbyState.hasOtherRequest('a')).toBe(true);
  });
});
