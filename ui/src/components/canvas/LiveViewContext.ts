import { createContext, useContext } from "react";
import type { ComponentEntry } from "@/api/definition";

/** What a query's node needs to show its live views and add one. */
export interface LiveViewSupport {
  /** The definition's reactions. */
  reactions: Record<string, ComponentEntry>;
  /** Every component's name. */
  names: Set<string>;
  /** The SSE reaction kind's published defaults, for the settings an entry omits. */
  defaults: Record<string, unknown>;
  /** Opens the editor on a new SSE reaction that reads `query`. */
  addLiveView: (query: string) => void;
}

export const LiveViewContext = createContext<LiveViewSupport>({
  reactions: {},
  names: new Set(),
  defaults: {},
  addLiveView: () => {},
});

export function useLiveViewSupport(): LiveViewSupport {
  return useContext(LiveViewContext);
}
