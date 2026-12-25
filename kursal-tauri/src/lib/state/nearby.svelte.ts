import type { NearbyPeerResponse } from '#lib/types.js';

export const nearbyPeerKey = (peer: NearbyPeerResponse) => `${peer.peerId}:${peer.origin}`;

function createNearbyState() {
  let peers = $state<NearbyPeerResponse[]>([]);
  // For incoming ConnectRequest decisions.
  let pendingRequests = $state<Record<string, string>>({});
  let connecting = $state<Set<string>>(new Set());
  let active = $state(false);
  let mySessionName = $state<string | null>(null);

  // The core returns them in random order. Shown peers keep their place, or a
  // tap can land on the wrong person.
  function setPeers(newPeers: NearbyPeerResponse[]) {
    const found = new Map(newPeers.map((peer) => [nearbyPeerKey(peer), peer]));
    const ordered: NearbyPeerResponse[] = [];
    for (const shown of peers) {
      const key = nearbyPeerKey(shown);
      const peer = found.get(key);
      if (!peer) continue;
      ordered.push(peer);
      found.delete(key);
    }
    peers = [...ordered, ...found.values()];
  }

  function addPendingRequest(peerId: string, sessionName: string) {
    pendingRequests = {
      ...pendingRequests,
      [peerId]: sessionName,
    };
  }

  function removePendingRequest(peerId: string) {
    const { [peerId]: _removed, ...rest } = pendingRequests;
    pendingRequests = rest;
  }

  function setConnecting(peerId: string, isConnecting: boolean) {
    const next = new Set(connecting);
    if (isConnecting) next.add(peerId);
    else next.delete(peerId);
    connecting = next;
  }

  function hasOtherRequest(peerId: string) {
    return [...Object.keys(pendingRequests), ...connecting].some((id) => id !== peerId);
  }

  function reset() {
    peers = [];
    pendingRequests = {};
    connecting = new Set();
    active = false;
    mySessionName = null;
  }

  return {
    get peers() {
      return peers;
    },
    get pendingRequests() {
      return pendingRequests;
    },
    get connecting() {
      return connecting;
    },
    get active() {
      return active;
    },
    get mySessionName() {
      return mySessionName;
    },
    set active(value: boolean) {
      active = value;
    },
    set mySessionName(value: string | null) {
      mySessionName = value;
    },
    setPeers,
    addPendingRequest,
    removePendingRequest,
    setConnecting,
    hasOtherRequest,
    reset,
  };
}

export const nearbyState = createNearbyState();
