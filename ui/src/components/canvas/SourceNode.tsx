import { memo } from "react";
import { type NodeProps } from "@xyflow/react";
import SourcePushPanel from "./SourcePushPanel";
import NodeShell from "./NodeShell";
import type { ComponentStatus } from "@/utils/colors";
import { startComponent, stopComponent } from "@/api/definition";
import { shortKind, sourceIcon } from "@/utils/kindIcons";

/** The kind whose listener the Server's push route forwards to. */
const PUSHABLE_KIND = "drasi.network/http-source";

interface SourceNodeData {
  id: string;
  kind: string;
  status: string;
  expanded?: boolean;
  locked?: boolean;
  properties?: Record<string, unknown>;
  instanceId?: string;
  error?: string;
  graphHandles?: "source" | "target" | "both";
  [key: string]: unknown;
}

export default memo(function SourceNode({ data, id: nodeId }: NodeProps) {
  const d = data as unknown as SourceNodeData;
  const Icon = sourceIcon(d.kind);
  const canPush = d.kind === PUSHABLE_KIND && d.status === "Running";
  const expanded = !!d.expanded;

  const handleStartStop = () => {
    if (!d.instanceId) return;
    if (d.status === "Running") {
      void stopComponent(d.instanceId, "sources", d.id).catch(() => undefined);
    } else if (d.status === "Stopped" || d.status === "Error") {
      void startComponent(d.instanceId, "sources", d.id).catch(() => undefined);
    }
  };

  return (
    <NodeShell
      nodeId={nodeId}
      cardClass="node-card-source"
      accentClass="text-drasi-source"
      collapsedWidth={180}
      expandedWidth={320}
      collapsedHeight={92}
      expandedHeight={250}
      status={d.status as ComponentStatus}
      expanded={expanded}
      canToggle={canPush}
      toggleTitle={expanded ? "Collapse" : "Push data"}
      locked={!!d.locked}
      handles={d.graphHandles ?? "source"}
      handleClass="!bg-drasi-source"
      onStartStop={handleStartStop}
      header={
        <>
          <div className="p-1.5 rounded-lg bg-drasi-source/20">
            <Icon size={16} className="text-drasi-source" />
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
        canPush ? <SourcePushPanel sourceId={d.id} instanceId={d.instanceId} /> : undefined
      }
    />
  );
})
