import { memo } from "react";
import type { Node, NodeProps } from "@xyflow/react";
import { Boxes } from "lucide-react";
import { SECTION_NOUN, type Section } from "@/api/definition";
import { SECTION_COLORS } from "@/utils/graph";
import type { ComponentStatus } from "@/utils/colors";
import NodeShell from "./NodeShell";

type ComponentFlowNode = Node<{
  name: string;
  section: Section;
  kind: string;
  status: string;
  locked?: boolean;
}>;

/** A continuous model that is not a Continuous Query, a bootstrap provider or a service. */
export default memo(function ComponentNode({ data, id }: NodeProps<ComponentFlowNode>) {
  const color = SECTION_COLORS[data.section];
  return (
    <NodeShell
      nodeId={id}
      cardClass="node-card"
      accentClass="text-drasi-text-secondary"
      collapsedWidth={200}
      expandedWidth={200}
      collapsedHeight={92}
      status={data.status as ComponentStatus}
      expanded={false}
      canToggle={false}
      locked={data.locked}
      handles="both"
      handleClass="!bg-drasi-text-secondary"
      header={
        <>
          <Boxes size={18} style={{ color }} className="shrink-0" />
          <div className="min-w-0">
            <div className="text-xs font-semibold text-drasi-text-primary truncate" title={data.name}>
              {data.name}
            </div>
            <div className="text-[10px] uppercase truncate" style={{ color }} title={data.kind}>
              {SECTION_NOUN[data.section]} · {data.kind}
            </div>
          </div>
        </>
      }
    />
  );
})
