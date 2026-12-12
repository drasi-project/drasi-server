import { useState, useCallback, useEffect, useMemo } from "react";
import { AnimatePresence, motion } from "framer-motion";
import { FileCode, LayoutGrid, RefreshCw } from "lucide-react";
import AppLayout from "@/layouts/AppLayout";
import FlowCanvas from "@/components/canvas/FlowCanvas";
import { LiveViewContext, type LiveViewSupport } from "@/components/canvas/LiveViewContext";
import type { EventEntry } from "@/components/events/EventPanel";
import LeftPanel from "@/components/sidebar/LeftPanel";
import IconRail, { type SidebarTab } from "@/components/sidebar/IconRail";
import ComponentPanel from "@/components/sidebar/ComponentPanel";
import ComponentsPanel from "@/components/sidebar/ComponentsPanel";
import DefinitionPanel from "@/components/sidebar/DefinitionPanel";
import HistoryPanel from "@/components/sidebar/HistoryPanel";
import PluginsPanel from "@/components/sidebar/PluginsPanel";
import InstancesPanel from "@/components/sidebar/InstancesPanel";
import LogsPanel from "@/components/sidebar/LogsPanel";
import InstanceSelector from "@/components/instances/InstanceSelector";
import InstancePickerDialog from "@/components/instances/InstancePickerDialog";
import CreateInstanceDialog from "@/components/instances/CreateInstanceDialog";
import CloneInstanceDialog from "@/components/instances/CloneInstanceDialog";
import ComponentEditor, { type EditorTarget } from "@/components/create/ComponentEditor";
import DefinitionEditor from "@/components/definition/DefinitionEditor";
import { useGraph } from "@/hooks/useGraph";
import { useDefinitionSchema } from "@/hooks/useDefinitionSchema";
import { useInstances } from "@/hooks/useInstances";
import { useConnectionState } from "@/hooks/useConnectionState";
import { useComponentEventLog } from "@/hooks/useComponentEventLog";
import { useTheme } from "@/hooks/useTheme";
import { removeNodeFromPersistedState } from "@/hooks/useCanvasPersistence";
import { SSE_REACTION_KIND, liveViewEntry } from "@/api/live-view";
import { kindDefaults, removeComponent, toApiError, type Section } from "@/api/definition";
import type { PipelineData } from "@/utils/graph";

export default function App() {
  const { theme, toggleTheme } = useTheme();

  const {
    instances,
    selectedId: selectedInstanceId,
    setSelectedId: setSelectedInstanceId,
    create: createInstanceApi,
    refresh: refreshInstances,
    requestedNotFound,
  } = useInstances();
  const [showCreateInstance, setShowCreateInstance] = useState(false);
  const [showCloneInstance, setShowCloneInstance] = useState(false);
  const [createInstancePrefilledId, setCreateInstancePrefilledId] = useState<string | undefined>(undefined);

  const graph = useGraph(selectedInstanceId);
  const schema = useDefinitionSchema(selectedInstanceId);
  const names = useMemo(
    () => new Map((graph.runtime?.components ?? []).filter((c) => c.id).map((c) => [c.id!, c.name])),
    [graph.runtime],
  );

  const [selected, setSelected] = useState<string | null>(null);
  const [editor, setEditor] = useState<EditorTarget | null>(null);
  const [sseDefaults, setSseDefaults] = useState<Record<string, unknown>>({});
  const hasSseReaction = Object.values(graph.definition?.reactions ?? {}).some((entry) => entry.kind === SSE_REACTION_KIND);
  useEffect(() => {
    if (!hasSseReaction) return;
    let active = true;
    kindDefaults(SSE_REACTION_KIND).then((defaults) => { if (active) setSseDefaults(defaults); }, () => undefined);
    return () => { active = false; };
  }, [hasSseReaction]);
  const liveViews = useMemo<LiveViewSupport>(() => ({
    reactions: graph.definition?.reactions ?? {},
    names: new Set(graph.components.map((component) => component.name)),
    defaults: sseDefaults,
    addLiveView: (query) => setEditor({
      mode: "create",
      section: "reactions",
      name: `${query}-live-view`,
      entry: liveViewEntry(query, window.location),
      settings: ["host", "port"],
      note: `A live view is an SSE reaction that reads ${query}; this page loads its snapshot and follows its event stream. ` +
        "Choose a free port for its listener. Its corsAllowedOrigins lets this page read it. " +
        "It is part of the definition: remove it like any other reaction.",
    }),
  }), [graph.definition, graph.components, sseDefaults]);
  const [definitionEditor, setDefinitionEditor] = useState<{ text?: string } | null>(null);
  const [events, setEvents] = useState<EventEntry[]>([]);
  useEffect(() => {
    setSelected(null);
    setEditor(null);
    setDefinitionEditor(null);
  }, [selectedInstanceId]);

  const connectionState = useConnectionState(selectedInstanceId ?? undefined);
  const { entries: sseEvents, clear: clearSseEvents } = useComponentEventLog(selectedInstanceId ?? undefined, names);

  // User-action events and lifecycle events, newest first, in one log.
  const mergedEvents = useMemo(() => {
    return [...events, ...sseEvents].sort(
      (a, b) => new Date(b.timestamp).getTime() - new Date(a.timestamp).getTime(),
    );
  }, [events, sseEvents]);

  const clearAllEvents = useCallback(() => {
    setEvents([]);
    clearSseEvents();
  }, [clearSseEvents]);

  const [sidebarTab, setSidebarTab] = useState<SidebarTab | null>(() => {
    try {
      return (localStorage.getItem("drasi-sidebar-tab") as SidebarTab) || null;
    } catch {
      return null;
    }
  });
  const [sidebarPinned, setSidebarPinned] = useState(() => {
    try {
      return localStorage.getItem("drasi-sidebar-pinned") === "true";
    } catch {
      return false;
    }
  });

  useEffect(() => {
    try {
      if (sidebarTab) {
        localStorage.setItem("drasi-sidebar-tab", sidebarTab);
      } else {
        localStorage.removeItem("drasi-sidebar-tab");
      }
    } catch { /* ignore */ }
  }, [sidebarTab]);
  useEffect(() => {
    try {
      localStorage.setItem("drasi-sidebar-pinned", String(sidebarPinned));
    } catch { /* ignore */ }
  }, [sidebarPinned]);

  const pipelineData: PipelineData = useMemo(
    () => ({ components: graph.components, instanceId: selectedInstanceId }),
    [graph.components, selectedInstanceId],
  );

  const selectedComponent = graph.components.find((component) => component.name === selected) ?? null;
  useEffect(() => {
    if (selected && !graph.loading && !selectedComponent) setSelected(null);
  }, [selected, selectedComponent, graph.loading]);

  const pushEvent = useCallback(
    (message: string, type: EventEntry["type"] = "info") => {
      setEvents((prev) => [
        {
          id: typeof crypto !== "undefined" && typeof crypto.randomUUID === "function"
            ? crypto.randomUUID()
            : `${Date.now()}-${Math.random().toString(36).substring(2, 11)}`,
          timestamp: new Date().toISOString(),
          message,
          type,
        },
        ...prev.slice(0, 49),
      ]);
    },
    [],
  );

  const changed = useCallback((message: string, type: EventEntry["type"] = "success") => {
    pushEvent(message, type);
    void graph.refresh();
    void refreshInstances();
  }, [pushEvent, graph, refreshInstances]);

  const handleNodeClick = useCallback((name: string) => {
    setSelected(name);
    setSidebarTab("component");
  }, []);

  const handlePaneClick = useCallback(() => {
    setSelected(null);
    if (!sidebarPinned) {
      setSidebarTab(null);
    }
  }, [sidebarPinned]);

  const handleDeleteNodes = useCallback(async (components: Array<{ name: string; section: Section }>) => {
    if (!selectedInstanceId) return;
    for (const { name, section } of components) {
      try {
        const result = await removeComponent(selectedInstanceId, section, name);
        removeNodeFromPersistedState(selectedInstanceId, `component-${name}`);
        pushEvent(`Removed ${name} (revision ${result.revision})`, "success");
      } catch (error) {
        pushEvent(`Failed to remove ${name}: ${toApiError(error).message} Select it to choose what happens to its data.`, "error");
      }
    }
    void graph.refresh();
  }, [selectedInstanceId, pushEvent, graph]);

  const handleCreateInstance = useCallback(
    async (definition: Record<string, unknown>) => {
      try {
        await createInstanceApi(definition);
        pushEvent(`Created instance: ${String((definition.instance as { id?: unknown })?.id)}`, "success");
        setShowCreateInstance(false);
        setCreateInstancePrefilledId(undefined);
      } catch (err) {
        const message = toApiError(err).message;
        pushEvent(`Failed to create instance: ${message}`, "error");
        throw new Error(message);
      }
    },
    [createInstanceApi, pushEvent],
  );

  if (requestedNotFound && !selectedInstanceId) {
    return (
      <>
        <InstancePickerDialog
          instances={instances}
          missingId={requestedNotFound}
          onSelect={setSelectedInstanceId}
          onCreateNew={() => {
            setCreateInstancePrefilledId(requestedNotFound);
            setShowCreateInstance(true);
          }}
        />
        {showCreateInstance && (
          <CreateInstanceDialog
            onSave={handleCreateInstance}
            onCancel={() => {
              setShowCreateInstance(false);
              setCreateInstancePrefilledId(undefined);
            }}
            initialId={createInstancePrefilledId}
          />
        )}
      </>
    );
  }

  const isEmpty = graph.components.length === 0;
  const counts = ["sources", "transformers", "reactions"].map((section) => ({
    section,
    count: graph.components.filter((component) => component.section === section).length,
  }));

  return (
    <AppLayout
      connectionState={connectionState}
      theme={theme}
      onToggleTheme={toggleTheme}
      instanceSlot={
        <InstanceSelector
          instances={instances}
          selectedId={selectedInstanceId}
          onSelect={setSelectedInstanceId}
          onCreateNew={() => setShowCreateInstance(true)}
        />
      }
    >
      <div className="flex h-full">
        <div className="flex-shrink-0">
          <IconRail
            activeTab={sidebarTab}
            onTabClick={(tab) => {
              if (sidebarTab === tab) {
                if (!sidebarPinned) setSidebarTab(null);
              } else {
                setSidebarTab(tab);
              }
            }}
            badges={mergedEvents.length > 0 ? { logs: mergedEvents.length } : {}}
            componentSelected={selected !== null}
          />
        </div>

        <AnimatePresence>
          {sidebarTab && (
            <motion.div
              key="sidebar-content"
              initial={{ width: 0 }}
              animate={{ width: 320 }}
              exit={{ width: 0 }}
              transition={{ duration: 0.2, ease: "easeInOut" }}
              className="flex-shrink-0 border-r border-[var(--drasi-border)] overflow-hidden"
            >
              <div style={{ width: 320 }} className="h-full">
                <LeftPanel
                  activeTab={sidebarTab}
                  pinned={sidebarPinned}
                  onTogglePin={() => setSidebarPinned((p) => !p)}
                >
                  {sidebarTab === "component" && selectedInstanceId && (
                    <ComponentPanel
                      instanceId={selectedInstanceId}
                      component={selectedComponent}
                      components={graph.components}
                      onNavigate={setSelected}
                      onEdit={(component) => setEditor({ mode: "edit", component })}
                      onChanged={(message, type) => changed(message, type)}
                    />
                  )}
                  {sidebarTab === "catalog" && (
                    <ComponentsPanel
                      schema={schema}
                      onStartCreate={(section, kind) => setEditor({ mode: "create", section, kind })}
                    />
                  )}
                  {sidebarTab === "definition" && (
                    <DefinitionPanel
                      instanceId={selectedInstanceId}
                      graph={graph}
                      onOpenEditor={(text) => setDefinitionEditor({ text })}
                    />
                  )}
                  {sidebarTab === "history" && (
                    <HistoryPanel
                      instanceId={selectedInstanceId}
                      revision={graph.runtime?.revision}
                      names={names}
                    />
                  )}
                  {sidebarTab === "plugins" && <PluginsPanel />}
                  {sidebarTab === "instances" && (
                    <InstancesPanel
                      instances={instances}
                      selectedId={selectedInstanceId}
                      onSelect={setSelectedInstanceId}
                      onCreateNew={() => setShowCreateInstance(true)}
                      onClone={() => setShowCloneInstance(true)}
                    />
                  )}
                  {sidebarTab === "logs" && (
                    <LogsPanel events={mergedEvents} onClear={clearAllEvents} />
                  )}
                </LeftPanel>
              </div>
            </motion.div>
          )}
        </AnimatePresence>

        <div className="flex-1 min-w-0 flex flex-col">
          <div className="px-4 py-2 border-b border-drasi-border bg-drasi-surface flex flex-wrap items-center gap-4 text-xs text-drasi-text-secondary">
            <span className="font-semibold text-drasi-text-primary">Graph</span>
            {graph.runtime && <>
              {counts.map(({ section, count }) => <span key={section}>{count} {section}</span>)}
              <span>revision {graph.runtime.revision}</span>
              <span>{graph.runtime.converged ? "running graph matches the definition" : "converging…"}</span>
            </>}
            <div className="flex-1" />
            <button className="action-btn-ghost text-xs flex items-center gap-1" onClick={() => setSidebarTab("catalog")} disabled={!selectedInstanceId}>
              <LayoutGrid size={12} /> Add a component
            </button>
            <button className="action-btn-ghost text-xs flex items-center gap-1" onClick={() => setDefinitionEditor({})} disabled={!selectedInstanceId}>
              <FileCode size={12} /> Edit the definition
            </button>
            <button className="action-btn-ghost text-xs flex items-center gap-1" onClick={() => void graph.refresh()} disabled={graph.loading || !selectedInstanceId}>
              <RefreshCw size={12} /> Refresh
            </button>
          </div>
          {graph.error && <div role="alert" className="p-3 text-xs text-drasi-error bg-drasi-error/10">
            Unable to read the instance: {graph.error}. {graph.definition ? "Showing the last definition read." : ""}
          </div>}
          {graph.loading ? (
            <div className="flex-1 flex items-center justify-center text-drasi-text-secondary">Loading the graph...</div>
          ) : isEmpty ? (
            <div className="flex-1 flex flex-col items-center justify-center gap-4 text-drasi-text-secondary">
              <p className="text-lg font-semibold text-drasi-text-primary">
                {graph.error ? "Graph unavailable" : selectedInstanceId ? "This instance has no components" : "No instance selected"}
              </p>
              <p className="text-sm max-w-md text-center">
                {graph.error
                  ? "Use Refresh to retry."
                  : "Add a source, a transformer (a query is a transformer) and a reaction from the Components tab, or write or import the whole graph as a definition."}
              </p>
            </div>
          ) : (
            <div className="flex-1 min-h-0">
              <LiveViewContext.Provider value={liveViews}>
                <FlowCanvas
                  key={selectedInstanceId}
                  data={pipelineData}
                  instanceId={selectedInstanceId}
                  onNodeClick={handleNodeClick}
                  onPaneClick={handlePaneClick}
                  onDeleteNodes={(components) => void handleDeleteNodes(components)}
                />
              </LiveViewContext.Provider>
            </div>
          )}
        </div>
      </div>

      {editor && selectedInstanceId && (
        <ComponentEditor
          key={editor.mode === "edit" ? `edit-${editor.component.name}` : `create-${editor.section}-${editor.kind ?? ""}-${editor.name ?? ""}`}
          instanceId={selectedInstanceId}
          target={editor}
          components={graph.components}
          schema={schema}
          onClose={() => setEditor(null)}
          onSaved={(message) => {
            setEditor(null);
            changed(message);
          }}
        />
      )}

      {definitionEditor && selectedInstanceId && (
        <DefinitionEditor
          instanceId={selectedInstanceId}
          schema={schema}
          names={names}
          initialText={definitionEditor.text}
          onClose={() => setDefinitionEditor(null)}
          onApplied={(message) => {
            setDefinitionEditor(null);
            changed(message);
          }}
        />
      )}

      {showCreateInstance && (
        <CreateInstanceDialog
          onSave={handleCreateInstance}
          onCancel={() => {
            setShowCreateInstance(false);
            setCreateInstancePrefilledId(undefined);
          }}
          initialId={createInstancePrefilledId}
        />
      )}

      {showCloneInstance && selectedInstanceId && (
        <CloneInstanceDialog
          sourceInstanceId={selectedInstanceId}
          sourceComponentCounts={{
            sources: graph.components.filter((c) => c.section === "sources").length,
            queries: graph.components.filter((c) => c.query).length,
            reactions: graph.components.filter((c) => c.section === "reactions").length,
          }}
          onSuccess={(newInstanceId) => {
            setShowCloneInstance(false);
            void refreshInstances();
            setSelectedInstanceId(newInstanceId);
          }}
          onCancel={() => setShowCloneInstance(false)}
        />
      )}
    </AppLayout>
  );
}
