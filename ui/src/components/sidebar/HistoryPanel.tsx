import { useCallback, useEffect, useState } from "react";
import { Loader2, RefreshCw } from "lucide-react";
import { listChanges, summarizeChange, toApiError, type ConfigurationChange } from "@/api/definition";

interface HistoryPanelProps {
  instanceId?: string;
  /** The instance's configuration revision; the history reloads when it moves. */
  revision?: number;
  /** The instance's component names by UUID. */
  names: Map<string, string>;
}

/** The instance's journal of configuration changes, newest first. */
export default function HistoryPanel({ instanceId, revision, names }: HistoryPanelProps) {
  const [changes, setChanges] = useState<ConfigurationChange[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    if (!instanceId) return;
    setLoading(true);
    try {
      setChanges(await listChanges(instanceId));
      setError(null);
    } catch (failure) {
      setError(toApiError(failure).message);
    } finally {
      setLoading(false);
    }
  }, [instanceId]);

  useEffect(() => {
    void load();
  }, [load, revision]);

  return (
    <div className="p-3 space-y-3">
      <div className="flex items-center justify-between">
        <span className="text-xs text-drasi-text-secondary">
          {revision !== undefined ? `Revision ${revision}` : "No instance"}
        </span>
        <button className="action-btn-ghost text-xs flex items-center gap-1" onClick={() => void load()} disabled={loading}>
          {loading ? <Loader2 size={12} className="animate-spin" /> : <RefreshCw size={12} />} Refresh
        </button>
      </div>
      {error && <p role="alert" className="text-xs text-drasi-error">{error}</p>}
      {!error && changes.length === 0 && !loading && (
        <p className="text-xs text-drasi-text-secondary">No changes are retained.</p>
      )}
      <ol className="space-y-2">
        {[...changes].reverse().map((change) => {
          const lines = summarizeChange(change, names);
          return (
            <li key={change.revision} className="p-2 rounded-lg bg-drasi-card border border-drasi-border">
              <div className="flex items-center justify-between gap-2">
                <span className="text-xs font-semibold text-drasi-text-primary">Revision {change.revision}</span>
                <span className="text-[10px] font-mono text-drasi-text-secondary truncate" title={change.requestId}>
                  {change.requestId}
                </span>
              </div>
              <ul className="mt-1 space-y-0.5 text-[11px] text-drasi-text-secondary">
                {lines.length === 0 ? <li>No change</li> : lines.map((line, index) => <li key={index}>{line}</li>)}
              </ul>
            </li>
          );
        })}
      </ol>
    </div>
  );
}
