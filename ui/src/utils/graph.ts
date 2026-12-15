import { MarkerType, type Node, type Edge } from "@xyflow/react";
import {
  SECTIONS,
  inputProducer,
  type ComponentEntry,
  type GraphDefinition,
  type InstanceRuntime,
  type RuntimeStatus,
  type Section,
} from "../api/definition.ts";

/** A component of the instance's definition with its running state. */
export interface GraphComponent {
  name: string;
  section: Section;
  entry: ComponentEntry;
  /** Whether the component is a Continuous Query (it has results). */
  query: boolean;
  id?: string;
  /** Absent while the graph has not built the component. */
  status?: RuntimeStatus;
  errorMessage?: string;
}

/** Joins the definition's entries with the running state of each component. */
export function graphComponents(
  definition: GraphDefinition | null,
  runtime: InstanceRuntime | null,
): GraphComponent[] {
  if (!definition) return [];
  const running = new Map((runtime?.components ?? []).map((component) => [component.name, component]));
  return SECTIONS.flatMap((section) =>
    Object.entries((definition[section] ?? {}) as Record<string, ComponentEntry>).map(([name, entry]) => {
      const state = running.get(name);
      return {
        name,
        section,
        entry,
        query: section === "continuousModels" && state?.role === "continuousModel" && state.continuousQuery === true,
        id: state?.id,
        status: state?.status,
        errorMessage: state?.errorMessage,
      };
    }),
  );
}


/** What a node on the canvas is: the three common kinds of component, and the others. */
export type CanvasComponentType = "source" | "query" | "reaction" | "component";

// Match the dimensions passed to NodeShell by each renderer.
const NODE_DIMENSIONS: Record<string, { collapsed: [number, number]; expanded: [number, number] }> = {
  sourceNode: { collapsed: [180, 92], expanded: [320, 250] },
  queryNode: { collapsed: [180, 92], expanded: [420, 280] },
  reactionNode: { collapsed: [180, 92], expanded: [300, 180] },
  componentNode: { collapsed: [200, 92], expanded: [200, 92] },
};

export function getNodeDimensions(node: Node): { width: number; height: number } {
  const spec = NODE_DIMENSIONS[node.type ?? ""];
  const [width, height] = spec
    ? (node.data.expanded ? spec.expanded : spec.collapsed)
    : [180, 92];
  return { width, height };
}

export interface PipelineData {
  components: GraphComponent[];
  instanceId?: string;
}

export function canvasComponentType(component: Pick<GraphComponent, "section" | "query">): CanvasComponentType {
  if (component.section === "sources") return "source";
  if (component.section === "reactions") return "reaction";
  if (component.section === "continuousModels" && component.query) return "query";
  return "component";
}

/** The query text of a Continuous Query. */
export function queryText(component: GraphComponent): string | undefined {
  const query = component.entry.config?.query;
  return typeof query === "string" ? query : undefined;
}

/** The names of the components `component` reads, with the port when it names one. */
export function componentInputs(component: GraphComponent, names: Set<string>) {
  return (component.entry.inputs ?? []).map((input) => inputProducer(input, names));
}

/** The bootstrap provider a component's `bootstrap` names. */
export function bootstrapProvider(component: GraphComponent): string | undefined {
  const bootstrap = component.entry.bootstrap as { provider?: unknown } | string | undefined;
  return typeof bootstrap === "object" && typeof bootstrap?.provider === "string" ? bootstrap.provider : undefined;
}

export const SECTION_COLORS: Record<Section | "query", string> = {
  sources: "#22c55e",
  query: "#3b82f6",
  continuousModels: "#f59e0b",
  reactions: "#8b5cf6",
  bootstrapProviders: "#14b8a6",
  services: "#06b6d4",
};

export function componentColor(component: Pick<GraphComponent, "section" | "query">): string {
  return component.query ? SECTION_COLORS.query : SECTION_COLORS[component.section];
}

/** The canvas: one node per component, an edge per input and per bootstrap provider. */
export function buildFlowGraph(data: PipelineData): {
  nodes: Node[];
  edges: Edge[];
} {
  const names = new Set(data.components.map((component) => component.name));
  const nodes: Node[] = data.components.map((component) => {
    const componentType = canvasComponentType(component);
    const config = component.entry.config ?? {};
    return {
      id: `component-${component.name}`,
      type: `${componentType}Node`,
      position: { x: 0, y: 0 },
      data: {
        id: component.name,
        name: component.name,
        section: component.section,
        componentType,
        kind: component.entry.kind,
        status: component.status ?? "Pending",
        error: component.errorMessage,
        entry: component.entry,
        properties: config,
        query: queryText(component),
        instanceId: data.instanceId,
        graphHandles: "both",
      },
    };
  });
  const edges: Edge[] = [];
  const edge = (from: string, to: string, label: string | undefined, kind: "data" | "bootstrap" | "control") => {
    if (!names.has(from)) return;
    edges.push({
      id: JSON.stringify([kind, from, to, label ?? ""]),
      source: `component-${from}`,
      target: `component-${to}`,
      type: "animatedEdge",
      label,
      animated: kind === "data",
      data: { kind },
      markerEnd: { type: MarkerType.ArrowClosed },
      style: {
        stroke: kind === "bootstrap" ? "#14b8a6" : kind === "control" ? "var(--drasi-edge)" : "#10b981",
        strokeWidth: 2,
        strokeDasharray: kind === "control" ? "5 5" : kind === "bootstrap" ? "2 4" : undefined,
      },
    });
  };
  for (const component of data.components) {
    for (const { producer, port } of componentInputs(component, names)) {
      edge(producer, component.name, port, "data");
    }
    const provider = bootstrapProvider(component);
    if (provider) edge(provider, component.name, "bootstrap", "bootstrap");
    for (const control of (component.entry.controlInputs as string[] | undefined) ?? []) {
      edge(control, component.name, "control", "control");
    }
  }
  return { nodes: layoutFlowNodes(nodes, edges), edges };
}

export function layoutFlowNodes(
  nodes: Node[],
  edges: Edge[],
  dimensions: (node: Node) => { width: number; height: number } = getNodeDimensions,
): Node[] {
  const visible = nodes.filter((n) => !n.hidden);
  const isProcessing = (node: Node) => node.data.section === "continuousModels";
  const processingGroup = visible.find(isProcessing)?.id;
  // Treat every continuous model as one layout group, without changing real edges.
  const groups = new Map(visible.map((node) => [
    node.id,
    isProcessing(node) ? processingGroup ?? node.id : node.id,
  ]));
  const outgoing = new Map([...groups.values()].map((id) => [id, new Set<string>()]));
  const incoming = new Set<string>();
  for (const edge of edges) {
    const from = groups.get(edge.source);
    const to = groups.get(edge.target);
    if (!edge.hidden && from !== undefined && to !== undefined && from !== to) {
      outgoing.get(from)!.add(to);
      incoming.add(to);
    }
  }
  const levels = new Map<string, number>();
  const queue: string[] = [];
  for (const id of outgoing.keys()) {
    if (!incoming.has(id)) {
      levels.set(id, 0);
      queue.push(id);
    }
  }
  let cursor = 0;
  const visitQueued = () => {
    while (cursor < queue.length) {
      const id = queue[cursor++];
      for (const next of outgoing.get(id) ?? []) {
        if (!levels.has(next)) {
          levels.set(next, levels.get(id)! + 1);
          queue.push(next);
        }
      }
    }
  };
  visitQueued();
  // Seed disconnected cycles as well as roots; each component is visited once.
  for (const id of outgoing.keys()) {
    if (!levels.has(id)) {
      levels.set(id, 0);
      queue.push(id);
      visitQueued();
    }
  }
  const columns = new Map<number, Node[]>();
  for (const node of visible) {
    const level = levels.get(groups.get(node.id)!) ?? 0;
    columns.set(level, [...(columns.get(level) ?? []), node]);
  }
  const positions = new Map<string, { x: number; y: number }>();
  let x = 50;
  for (const [, column] of [...columns].sort(([a], [b]) => a - b)) {
    let y = 60;
    for (const node of column) {
      positions.set(node.id, { x, y });
      y += dimensions(node).height + 60;
    }
    x += Math.max(...column.map((n) => dimensions(n).width)) + 100;
  }
  return nodes.map((node) => ({ ...node, position: positions.get(node.id) ?? node.position }));
}

/**
 * Moves each node not in `placed` down from its layout position until it
 * overlaps no other node, so a new component never covers one the user
 * arranged.
 */
export function placeNewNodes(
  nodes: Node[],
  placed: Set<string>,
  dimensions: (node: Node) => { width: number; height: number } = getNodeDimensions,
): Node[] {
  const result: Node[] = nodes.filter((node) => placed.has(node.id));
  const overlaps = (node: Node, position: { x: number; y: number }) => {
    const size = dimensions(node);
    return result.some((other) => {
      const otherSize = dimensions(other);
      return position.x < other.position.x + otherSize.width && other.position.x < position.x + size.width &&
        position.y < other.position.y + otherSize.height && other.position.y < position.y + size.height;
    });
  };
  for (const node of nodes) {
    if (placed.has(node.id)) continue;
    const position = { ...node.position };
    while (overlaps(node, position)) position.y += dimensions(node).height + 40;
    result.push({ ...node, position });
  }
  const order = new Map(nodes.map((node, index) => [node.id, index]));
  return result.sort((a, b) => order.get(a.id)! - order.get(b.id)!);
}

