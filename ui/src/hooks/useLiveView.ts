import { useEffect, useState } from "react";
import { subscribeLiveView, type LiveRow, type LiveViewEndpoint } from "@/api/live-view";

/** The rows of a query as an SSE reaction streams them, kept current while `endpoint` is set. */
export function useLiveView(endpoint: LiveViewEndpoint | undefined): {
  results: LiveRow[];
  loading: boolean;
  error: string | null;
  streaming: boolean;
} {
  const [results, setResults] = useState<LiveRow[]>([]);
  const [status, setStatus] = useState({ loading: false, streaming: false, error: null as string | null });
  const events = endpoint?.events;
  const snapshot = endpoint?.snapshot;
  const alias = endpoint?.alias;

  useEffect(() => {
    setResults([]);
    if (!events || !snapshot || !alias) {
      setStatus({ loading: false, streaming: false, error: null });
      return;
    }
    return subscribeLiveView({ events, snapshot, alias }, { onRows: setResults, onStatus: setStatus });
  }, [events, snapshot, alias]);

  return { results, ...status };
}
