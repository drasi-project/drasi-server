import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  exportDefinition,
  getRuntime,
  listQueryNames,
  toApiError,
  type GraphDefinition,
  type InstanceRuntime,
} from "@/api/definition";
import { subscribeComponentEvents } from "@/hooks/componentEvents";
import { graphComponents, type GraphComponent } from "@/utils/graph";

export type { GraphComponent };

export interface Graph {
  definition: GraphDefinition | null;
  runtime: InstanceRuntime | null;
  components: GraphComponent[];
  loading: boolean;
  error: string | null;
  refresh: () => Promise<void>;
}

/**
 * The instance's definition and running state. Lifecycle events update a
 * component's status; an added or removed component, or one the graph has
 * not reported yet, reloads both.
 */
export function useGraph(instanceId?: string): Graph {
  const [definition, setDefinition] = useState<GraphDefinition | null>(null);
  const [runtime, setRuntime] = useState<InstanceRuntime | null>(null);
  const [queryNames, setQueryNames] = useState<Set<string>>(new Set());
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const current = useRef(instanceId);
  current.current = instanceId;
  const reload = useRef<ReturnType<typeof setTimeout> | null>(null);

  const refresh = useCallback(async () => {
    const requested = instanceId;
    if (!requested) {
      setDefinition(null);
      setRuntime(null);
      setLoading(false);
      return;
    }
    try {
      const [nextDefinition, nextRuntime, names] = await Promise.all([
        exportDefinition(requested),
        getRuntime(requested),
        listQueryNames(requested),
      ]);
      if (current.current !== requested) return;
      setDefinition(nextDefinition);
      setRuntime(nextRuntime);
      setQueryNames(new Set(names));
      setError(null);
    } catch (failure) {
      if (current.current !== requested) return;
      setError(toApiError(failure).message);
    } finally {
      if (current.current === requested) setLoading(false);
    }
  }, [instanceId]);

  const scheduleRefresh = useCallback(() => {
    if (reload.current) clearTimeout(reload.current);
    reload.current = setTimeout(() => {
      reload.current = null;
      void refresh();
    }, 250);
  }, [refresh]);

  useEffect(() => {
    setDefinition(null);
    setRuntime(null);
    setLoading(true);
    void refresh();
    return () => {
      if (reload.current) clearTimeout(reload.current);
    };
  }, [refresh]);

  useEffect(() => {
    if (!instanceId) return;
    return subscribeComponentEvents((event) => {
      if (current.current !== instanceId) return;
      if (event.status === "Added" || event.status === "Removed") {
        scheduleRefresh();
        return;
      }
      setRuntime((previous) => {
        if (!previous) return previous;
        const index = previous.components.findIndex((component) => component.id === event.componentId);
        if (index < 0) {
          scheduleRefresh();
          return previous;
        }
        const components = [...previous.components];
        components[index] = {
          ...components[index],
          status: event.status,
          errorMessage: event.status === "Error" ? event.message : undefined,
        };
        return { ...previous, components };
      });
    }, instanceId);
  }, [instanceId, scheduleRefresh]);

  const components = useMemo(
    () => graphComponents(definition, runtime, queryNames),
    [definition, runtime, queryNames],
  );

  return { definition, runtime, components, loading, error, refresh };
}
