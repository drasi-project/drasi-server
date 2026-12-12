import { memo } from "react";
import { type NodeProps } from "@xyflow/react";
import { Activity } from "lucide-react";
import NodeShell from "./NodeShell";
import type { ComponentStatus } from "@/utils/colors";
import { startComponent, stopComponent } from "@/api/definition";
import { reactionIcon, shortKind } from "@/utils/kindIcons";

interface ReactionNodeData {
  id: string;
  kind: string;
  status: string;
  expanded?: boolean;
  locked?: boolean;
  properties?: Record<string, unknown>;
  error?: string;
  graphHandles?: "source" | "target" | "both";
  instanceId?: string;
  [key: string]: unknown;
}

export default memo(function ReactionNode({ data, id: nodeId }: NodeProps) {
  const d = data as unknown as ReactionNodeData;
  const Icon = reactionIcon(d.kind);
  const expanded = !!d.expanded;

  const handleStartStop = () => {
    if (!d.instanceId) return;
    if (d.status === "Running") {
      void stopComponent(d.instanceId, "reactions", d.id).catch(() => undefined);
    } else if (d.status === "Stopped" || d.status === "Error") {
      void startComponent(d.instanceId, "reactions", d.id).catch(() => undefined);
    }
  };

  return (
    <NodeShell
      nodeId={nodeId}
      cardClass="node-card-reaction"
      accentClass="text-drasi-reaction"
      collapsedWidth={180}
      expandedWidth={300}
      collapsedHeight={92}
      expandedHeight={180}
      status={d.status as ComponentStatus}
      expanded={expanded}
      canToggle={false}
      toggleTitle={expanded ? "Collapse" : "View activity"}
      locked={!!d.locked}
      handles={d.graphHandles ?? "target"}
      handleClass="!bg-drasi-reaction"
      onStartStop={handleStartStop}
      header={
        <>
          <div className="p-1.5 rounded-lg bg-drasi-reaction/20">
            <Icon size={16} className="text-drasi-reaction" />
          </div>
          <div className="flex-1 min-w-0">
            <div className="text-xs font-semibold text-drasi-text-primary truncate">
              {d.id}
            </div>
            <div className="text-[10px] text-drasi-text-secondary uppercase tracking-wider truncate" title={d.kind}>
              {shortKind(d.kind)}
            </div>
          </div>
        </>
      }
      expandContent={
        <div className="mt-3 pt-3 border-t border-drasi-border">
          {/* Runtime activity - placeholder for future event stream */}
          {d.status === "Running" ? (
            <div className="space-y-2">
              <div className="flex items-center gap-2">
                <div className="text-[9px] uppercase tracking-wider text-drasi-text-secondary font-semibold">
                  Activity
                </div>
                <Activity size={10} className="text-drasi-reaction animate-pulse" />
              </div>
              <div className="text-[10px] text-drasi-text-secondary italic text-center py-4 bg-drasi-bg rounded border border-drasi-border">
                Event stream coming soon
              </div>
            </div>
          ) : (
            <div className="text-[10px] text-drasi-text-secondary italic text-center py-4">
              Start reaction to see activity
            </div>
          )}
        </div>
      }
    />
  );
})
