import { useMemo, useState } from "react";
import yaml from "js-yaml";
import { AlertCircle, ArrowDownToLine, ArrowUpFromLine, Info, Pencil } from "lucide-react";
import Editor from "@monaco-editor/react";
import StatusBadge from "@/components/shared/StatusBadge";
import ActionButtons from "@/components/shared/ActionButtons";
import QueryCodeViewer from "@/components/inspector/QueryCodeViewer";
import {
  SECTION_NOUN,
  lifecycleCollection,
  removeComponent,
  startComponent,
  stopComponent,
  toApiError,
  type DataDecision,
} from "@/api/definition";
import type { GraphComponent } from "@/hooks/useGraph";
import { bootstrapProvider, componentColor, componentInputs, queryText } from "@/utils/graph";
import type { ComponentStatus } from "@/utils/colors";

interface ComponentPanelProps {
  instanceId: string;
  component: GraphComponent | null;
  components: GraphComponent[];
  onNavigate: (name: string) => void;
  onEdit: (component: GraphComponent) => void;
  onChanged: (message: string, type?: "success" | "error") => void;
}

type Pending = { message: string; data: boolean; retire: boolean } | null;

/** The selected component: its state, what it reads and what reads it, and its definition entry. */
export default function ComponentPanel({ instanceId, component, components, onNavigate, onEdit, onChanged }: ComponentPanelProps) {
  const [pending, setPending] = useState<Pending>(null);
  const [isDark] = useState(document.documentElement.classList.contains("dark"));
  const names = useMemo(() => new Set(components.map((item) => item.name)), [components]);

  if (!component) {
    return (
      <div className="flex flex-col items-center justify-center h-full gap-3 px-4 text-center">
        <Info size={32} className="text-[var(--drasi-text-secondary)] opacity-30" />
        <p className="text-sm font-medium text-[var(--drasi-text-primary)]">No component selected</p>
        <p className="text-xs text-[var(--drasi-text-secondary)]">Select a component on the canvas to view its details.</p>
      </div>
    );
  }

  const status = (component.status ?? "Pending") as ComponentStatus;
  const collection = lifecycleCollection(component.section, component.query);
  const color = componentColor(component);
  const inputs = componentInputs(component, names);
  const readers = components.filter((item) =>
    componentInputs(item, names).some((input) => input.producer === component.name)
    || bootstrapProvider(item) === component.name);
  const provider = bootstrapProvider(component);
  const query = component.query ? queryText(component) : undefined;
  const statusOf = (name: string) => (components.find((item) => item.name === name)?.status ?? "Pending") as ComponentStatus;

  const lifecycle = async (action: "start" | "stop") => {
    if (!collection) return;
    try {
      await (action === "start" ? startComponent : stopComponent)(instanceId, collection, component.name);
    } catch (error) {
      onChanged(`Failed to ${action} ${component.name}: ${toApiError(error).message}`, "error");
    }
  };

  const remove = async (options: { data?: DataDecision; retire?: boolean } = {}) => {
    try {
      const result = await removeComponent(instanceId, component.section, component.name, options);
      setPending(null);
      onChanged(`Removed ${SECTION_NOUN[component.section]} ${component.name} (revision ${result.revision})`);
    } catch (error) {
      const failure = toApiError(error);
      const data = failure.message.includes("data=keep");
      const retire = failure.message.includes("retire=true");
      if (data || retire) {
        setPending({ message: failure.message, data, retire });
      } else {
        setPending(null);
        onChanged(`Failed to remove ${component.name}: ${failure.message}`, "error");
      }
    }
  };

  return (
    <div className="flex flex-col min-w-0 overflow-hidden">
      <div className="p-3 border-b border-[var(--drasi-border)]" style={{ borderTopColor: color, borderTopWidth: 3 }}>
        <div className="min-w-0 mb-2">
          <h2 className="text-sm font-bold text-[var(--drasi-text-primary)] truncate">{component.name}</h2>
          <div className="flex items-center gap-1.5 min-w-0">
            <span
              className="px-1.5 py-0.5 rounded text-[9px] font-bold tracking-wider truncate"
              style={{ backgroundColor: `${color}20`, color, border: `1px solid ${color}40` }}
              title={component.entry.kind}
            >
              {component.entry.kind}
            </span>
            <span className="text-[10px] text-[var(--drasi-text-secondary)] shrink-0">
              {component.query ? "query" : SECTION_NOUN[component.section]}
            </span>
          </div>
        </div>
        <div className="flex items-center justify-between">
          <StatusBadge status={status} size="sm" />
          <div className="flex items-center gap-1">
            <button
              onClick={() => onEdit(component)}
              className="p-1.5 rounded-md text-drasi-text-secondary hover:text-drasi-text-primary hover:bg-drasi-card"
              title="Edit"
              aria-label={`Edit ${component.name}`}
            >
              <Pencil size={14} />
            </button>
            <ActionButtons
              status={status}
              componentName={component.name}
              onStart={collection ? () => void lifecycle("start") : undefined}
              onStop={collection ? () => void lifecycle("stop") : undefined}
              onDelete={() => void remove()}
              deleteDisabled={readers.length > 0}
              deleteDisabledReason={readers.length > 0
                ? `Remove or change what reads it first: ${readers.map((reader) => reader.name).join(", ")}`
                : undefined}
              compact
            />
          </div>
        </div>
        {component.status === undefined && (
          <p className="mt-2 text-[10px] text-drasi-text-secondary">The graph has not built this component yet.</p>
        )}
      </div>

      {pending && (
        <div role="alert" className="p-3 border-b border-[var(--drasi-border)] bg-drasi-warning/10 space-y-2">
          <p className="text-xs text-drasi-text-primary">{pending.message}</p>
          <div className="flex flex-wrap gap-2">
            {pending.data && (
              <>
                <button className="action-btn-ghost text-xs" onClick={() => void remove({ data: "keep", retire: pending.retire || undefined })}>Remove and keep its data</button>
                <button className="action-btn-danger text-xs" onClick={() => void remove({ data: "erase", retire: pending.retire || undefined })}>Remove and erase its data</button>
              </>
            )}
            {!pending.data && pending.retire && (
              <button className="action-btn-danger text-xs" onClick={() => void remove({ retire: true })}>Remove and retire its recovery state</button>
            )}
            <button className="action-btn-ghost text-xs" onClick={() => setPending(null)}>Cancel</button>
          </div>
        </div>
      )}

      {component.status === "Error" && component.errorMessage && (
        <div className="p-3 border-b border-[var(--drasi-border)] flex items-start gap-2 text-xs text-drasi-error">
          <AlertCircle size={14} className="shrink-0 mt-0.5" />
          <span>{component.errorMessage}</span>
        </div>
      )}

      {component.entry.description && (
        <p className="p-3 border-b border-[var(--drasi-border)] text-xs text-drasi-text-secondary">{component.entry.description}</p>
      )}

      <div className="p-3 border-b border-[var(--drasi-border)] space-y-3">
        <ComponentList
          title="Reads"
          icon={<ArrowDownToLine size={11} />}
          items={[
            ...inputs.map(({ producer, port }) => ({ name: producer, detail: port })),
            ...(provider ? [{ name: provider, detail: "bootstrap" }] : []),
          ]}
          names={names}
          statusOf={statusOf}
          onNavigate={onNavigate}
        />
        <ComponentList
          title="Read by"
          icon={<ArrowUpFromLine size={11} />}
          items={readers.map((reader) => ({ name: reader.name, detail: bootstrapProvider(reader) === component.name ? "bootstrap" : undefined }))}
          names={names}
          statusOf={statusOf}
          onNavigate={onNavigate}
        />
      </div>

      {query !== undefined && (
        <div className="p-3 border-b border-[var(--drasi-border)]">
          <QueryCodeViewer
            query={query}
            queryLanguage={String(component.entry.config?.language ?? "Cypher")}
          />
        </div>
      )}

      <div className="p-3">
        <div className="text-[10px] font-semibold text-drasi-text-secondary uppercase tracking-wider mb-2">Definition entry</div>
        <div className="rounded-lg border border-drasi-border overflow-hidden">
          <Editor
            height="220px"
            language="yaml"
            value={yaml.dump({ [component.name]: component.entry }, { noRefs: true })}
            theme={isDark ? "vs-dark" : "vs"}
            options={{ readOnly: true, minimap: { enabled: false }, lineNumbers: "off", fontSize: 11, scrollBeyondLastLine: false }}
          />
        </div>
      </div>
    </div>
  );
}

function ComponentList({ title, icon, items, names, statusOf, onNavigate }: {
  title: string;
  icon: React.ReactNode;
  items: { name: string; detail?: string }[];
  names: Set<string>;
  statusOf: (name: string) => ComponentStatus;
  onNavigate: (name: string) => void;
}) {
  return (
    <div>
      <div className="flex items-center gap-1 text-[10px] font-semibold text-drasi-text-secondary uppercase tracking-wider mb-1">
        {icon} {title}
      </div>
      {items.length === 0 ? (
        <p className="text-[11px] text-drasi-text-secondary italic">None</p>
      ) : (
        <ul className="space-y-1">
          {items.map((item, index) => (
            <li key={`${item.name}-${index}`} className="flex items-center justify-between gap-2 px-2 py-1 rounded bg-drasi-card border border-drasi-border/60">
              {names.has(item.name) ? (
                <button className="text-xs font-medium text-drasi-text-primary hover:underline truncate" onClick={() => onNavigate(item.name)}>
                  {item.name}
                </button>
              ) : (
                <span className="text-xs text-drasi-error truncate" title="Not declared in this definition">{item.name}</span>
              )}
              <span className="flex items-center gap-2 shrink-0">
                {item.detail && <span className="text-[10px] font-mono text-drasi-text-secondary">{item.detail}</span>}
                {names.has(item.name) && <StatusBadge status={statusOf(item.name)} size="sm" />}
              </span>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
