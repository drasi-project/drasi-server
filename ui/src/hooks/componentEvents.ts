import { instancePath } from "@/api/paths";
import type { ComponentEvent } from "@/api/types";

// ---------------------------------------------------------------------------
// Shared EventSource singleton per instance
//
// Browsers limit the number of concurrent HTTP/1.1 connections per domain
// (typically 6). Each EventSource holds one connection open permanently.
// Previously, useSources, useQueries, and useReactions each opened their own
// EventSource to the same /events endpoint — consuming 3 connections just for
// SSE.  This left only 3 connections for API calls, and if any additional SSE
// streams were open (inspector panels), new requests would queue indefinitely.
//
// This module shares a single EventSource per instance across all subscribers.
// ---------------------------------------------------------------------------

type Listener = (event: ComponentEvent) => void;

export type ConnectionState = "connected" | "connecting" | "disconnected" | "unselected";
type ConnectionListener = (state: ConnectionState) => void;

interface SharedES {
  es: EventSource;
  listeners: Set<Listener>;
  connectionListeners: Set<ConnectionListener>;
  connectionState: ConnectionState;
}

const sharedSources = new Map<string, SharedES>();

function notifyConnectionState(shared: SharedES, state: ConnectionState) {
  shared.connectionState = state;
  for (const listener of shared.connectionListeners) {
    listener(state);
  }
}

/**
 * Subscribe to the global component events SSE stream.
 * Multiple subscribers share the same underlying EventSource connection.
 * Returns a cleanup function to unsubscribe.
 */
export function subscribeComponentEvents(
  onEvent: Listener,
  instanceId: string,
): () => void {
  const key = instanceId;

  let shared = sharedSources.get(key);
  if (!shared) {
    const path = `/api/v1${instancePath(instanceId, "events")}`;

    const es = new EventSource(path);
    shared = { es, listeners: new Set(), connectionListeners: new Set(), connectionState: "connecting" };
    const ref = shared;

    es.onopen = () => {
      notifyConnectionState(ref, "connected");
    };

    es.onmessage = (msg) => {
      // Any message (including heartbeats) confirms we're connected
      if (ref.connectionState !== "connected") {
        notifyConnectionState(ref, "connected");
      }
      try {
        const event: ComponentEvent = JSON.parse(msg.data);
        for (const listener of ref.listeners) {
          listener(event);
        }
      } catch {
        // Skip heartbeats and malformed events
      }
    };

    es.onerror = () => {
      // EventSource auto-reconnects; readyState tells us which state we're in
      const state = es.readyState === EventSource.CONNECTING ? "connecting" : "disconnected";
      notifyConnectionState(ref, state);
    };

    sharedSources.set(key, shared);
  }

  shared.listeners.add(onEvent);

  return () => {
    const s = sharedSources.get(key);
    if (!s) return;
    s.listeners.delete(onEvent);
    if (s.listeners.size === 0 && s.connectionListeners.size === 0) {
      s.es.close();
      sharedSources.delete(key);
    }
  };
}

/**
 * Subscribe to SSE connection state changes.
 * Returns the current state immediately via callback, then notifies on changes.
 * Returns a cleanup function to unsubscribe.
 */
export function subscribeConnectionState(
  onState: ConnectionListener,
  instanceId: string,
): () => void {
  const key = instanceId;

  let shared = sharedSources.get(key);
  if (!shared) {
    // Create the EventSource if it doesn't exist yet
    // (subscribeComponentEvents creates it, but connection monitoring may start first)
    const path = `/api/v1${instancePath(instanceId, "events")}`;

    const es = new EventSource(path);
    shared = { es, listeners: new Set(), connectionListeners: new Set(), connectionState: "connecting" };
    const ref = shared;

    es.onopen = () => {
      notifyConnectionState(ref, "connected");
    };

    es.onmessage = (msg) => {
      if (ref.connectionState !== "connected") {
        notifyConnectionState(ref, "connected");
      }
      try {
        const event: ComponentEvent = JSON.parse(msg.data);
        for (const listener of ref.listeners) {
          listener(event);
        }
      } catch {
        // Skip heartbeats and malformed events
      }
    };

    es.onerror = () => {
      const state = es.readyState === EventSource.CONNECTING ? "connecting" : "disconnected";
      notifyConnectionState(ref, state);
    };

    sharedSources.set(key, shared);
  }

  shared.connectionListeners.add(onState);

  // Immediately notify current state
  onState(shared.connectionState);

  return () => {
    const s = sharedSources.get(key);
    if (!s) return;
    s.connectionListeners.delete(onState);
    if (s.listeners.size === 0 && s.connectionListeners.size === 0) {
      s.es.close();
      sharedSources.delete(key);
    }
  };
}
