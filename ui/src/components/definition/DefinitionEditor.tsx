import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { OnMount } from "@monaco-editor/react";
import { AlertTriangle, Download, Eye, Loader2, RefreshCw, Send, Upload, X } from "lucide-react";
import {
  applyDefinition,
  exportDefinitionYaml,
  previewDefinition,
  summarizeChange,
  toApiError,
  type ApplyMode,
  type ConfigurationChange,
  type Issue,
} from "@/api/definition";
import type { DefinitionSchema } from "@/hooks/useDefinitionSchema";
import { editorDefinitionSchema, locationRange } from "@/utils/definitionSchema";
import YamlConfigEditor from "@/components/create/YamlConfigEditor";

interface DefinitionEditorProps {
  instanceId: string;
  schema: DefinitionSchema;
  /** The instance's component names by UUID, to name them in a change. */
  names: Map<string, string>;
  /** Text to start from instead of the instance's definition, for an import. */
  initialText?: string;
  onClose: () => void;
  onApplied: (message: string) => void;
}

type Editor = Parameters<OnMount>[0];
type Monaco = Parameters<OnMount>[1];

/**
 * The instance's whole definition as YAML: export it, change it, preview
 * the change and apply it, as a merge (add and update) or a replace (the
 * definition is the whole graph).
 */
export default function DefinitionEditor({ instanceId, schema, names, initialText, onClose, onApplied }: DefinitionEditorProps) {
  const [text, setText] = useState(initialText ?? "");
  const [loading, setLoading] = useState(initialText === undefined);
  const [mode, setMode] = useState<ApplyMode>(initialText === undefined ? "replace" : "merge");
  const [preview, setPreview] = useState<{ text: string; mode: ApplyMode; change: ConfigurationChange } | null>(null);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<{ message: string; issues: Issue[]; decisions: boolean } | null>(null);
  const [keepData, setKeepData] = useState("");
  const [eraseData, setEraseData] = useState("");
  const [retire, setRetire] = useState(false);
  const editor = useRef<{ editor: Editor; monaco: Monaco } | null>(null);
  const fileInput = useRef<HTMLInputElement | null>(null);
  const editorSchema = useMemo(() => (schema.schema ? editorDefinitionSchema(schema.schema) : {}), [schema.schema]);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      setText(await exportDefinitionYaml(instanceId));
      setFailure(null);
      setPreview(null);
    } catch (error) {
      setFailure({ message: toApiError(error).message, issues: [], decisions: false });
    } finally {
      setLoading(false);
    }
  }, [instanceId]);

  useEffect(() => {
    if (initialText === undefined) void load();
  }, [initialText, load]);

  // The Server's problems, as markers at their place in the text.
  useEffect(() => {
    const mounted = editor.current;
    const model = mounted?.editor.getModel();
    if (!mounted || !model) return;
    const markers = (failure?.issues ?? []).map((issue) => {
      const range = locationRange(model.getValue(), issue.location);
      const start = model.getPositionAt(range?.[0] ?? 0);
      const end = model.getPositionAt(range?.[1] ?? 0);
      return {
        severity: mounted.monaco.MarkerSeverity.Error,
        message: `${issue.location}: ${issue.message}`,
        startLineNumber: start.lineNumber,
        startColumn: start.column,
        endLineNumber: end.lineNumber,
        endColumn: end.column,
      };
    });
    mounted.monaco.editor.setModelMarkers(model, "drasi-server", markers);
  }, [failure]);

  const report = (error: unknown) => {
    const apiError = toApiError(error);
    setFailure({
      message: apiError.message,
      issues: apiError.issues,
      decisions: /durable data|retire/.test(apiError.message),
    });
  };

  const runPreview = async () => {
    setBusy(true);
    try {
      const change = await previewDefinition(instanceId, text, mode);
      setPreview({ text, mode, change });
      setFailure(null);
      return change;
    } catch (error) {
      setPreview(null);
      report(error);
      return null;
    } finally {
      setBusy(false);
    }
  };

  const apply = async () => {
    const current = preview && preview.text === text && preview.mode === mode ? preview.change : await runPreview();
    if (!current) return;
    setBusy(true);
    try {
      const result = await applyDefinition(instanceId, text, {
        mode,
        expectedRevision: current.fromRevision,
        keepData: keepData.trim() || undefined,
        eraseData: eraseData.trim() || undefined,
        retire: retire || undefined,
      });
      onApplied(`Applied the definition (${mode}): revision ${result.change.revision}${result.writeBackError ? `; the Server configuration file was not written: ${result.writeBackError}` : ""}`);
    } catch (error) {
      report(error);
    } finally {
      setBusy(false);
    }
  };

  const download = () => {
    const url = URL.createObjectURL(new Blob([text], { type: "application/yaml" }));
    const link = document.createElement("a");
    link.href = url;
    link.download = `${instanceId}.definition.yaml`;
    link.click();
    URL.revokeObjectURL(url);
  };

  const reveal = (issue: Issue) => {
    const mounted = editor.current;
    const model = mounted?.editor.getModel();
    const range = model ? locationRange(model.getValue(), issue.location) : undefined;
    if (!mounted || !model || !range) return;
    const position = model.getPositionAt(range[0]);
    mounted.editor.revealPositionInCenter(position);
    mounted.editor.setPosition(position);
    mounted.editor.focus();
  };

  const lines = preview && preview.text === text && preview.mode === mode ? summarizeChange(preview.change, names) : null;

  return (
    <div className="fixed inset-y-0 right-0 w-[min(960px,100vw)] bg-drasi-surface border-l border-drasi-border z-50 flex flex-col animate-slide-in-right">
      <div className="flex-shrink-0 border-b border-drasi-border p-4 flex items-start justify-between gap-4">
        <div>
          <h2 className="text-lg font-bold text-drasi-text-primary">Definition of {instanceId}</h2>
          <p className="text-xs text-drasi-text-secondary">
            Edit the graph as YAML, preview what changes, then apply it. Every apply is recorded in the instance's history.
          </p>
        </div>
        <button onClick={onClose} aria-label="Close" className="p-1.5 rounded-lg hover:bg-drasi-card text-drasi-text-secondary">
          <X size={18} />
        </button>
      </div>

      <div className="flex-shrink-0 px-4 py-2 border-b border-drasi-border flex flex-wrap items-center gap-2 text-xs">
        <label className="flex items-center gap-2">
          <span className="text-drasi-text-secondary">Apply as</span>
          <select value={mode} onChange={(event) => setMode(event.target.value as ApplyMode)} className="field-input !w-auto !py-1">
            <option value="replace">Replace: the instance becomes exactly this definition</option>
            <option value="merge">Merge: add and update, remove nothing</option>
          </select>
        </label>
        <div className="flex-1" />
        <button className="action-btn-ghost text-xs flex items-center gap-1" onClick={() => void load()} disabled={busy}>
          <RefreshCw size={12} /> Reload from server
        </button>
        <button className="action-btn-ghost text-xs flex items-center gap-1" onClick={() => fileInput.current?.click()}>
          <Upload size={12} /> Open file
        </button>
        <input
          ref={fileInput}
          type="file"
          accept=".yaml,.yml,.json"
          className="hidden"
          aria-label="Definition file"
          onChange={(event) => {
            const file = event.target.files?.[0];
            if (file) void file.text().then((content) => {
              setText(content);
              setPreview(null);
            });
            event.target.value = "";
          }}
        />
        <button className="action-btn-ghost text-xs flex items-center gap-1" onClick={download}>
          <Download size={12} /> Download
        </button>
      </div>

      <div className="flex-1 min-h-0 grid grid-cols-[1fr_300px]">
        <div className="min-h-0 p-3">
          {loading ? (
            <div className="h-full flex items-center justify-center text-drasi-text-secondary text-sm">
              <Loader2 size={16} className="animate-spin mr-2" /> Loading the definition…
            </div>
          ) : (
            <YamlConfigEditor
              schema={editorSchema}
              path={`definition-${instanceId}.yaml`}
              value={text}
              height="calc(100vh - 220px)"
              onChange={(value) => setText(value)}
              onMount={(mountedEditor, monaco) => {
                editor.current = { editor: mountedEditor, monaco };
              }}
            />
          )}
        </div>
        <aside className="min-h-0 overflow-y-auto border-l border-drasi-border p-3 space-y-3">
          <div className="text-[10px] font-semibold text-drasi-text-secondary uppercase tracking-wider">Change</div>
          {lines ? (
            lines.length === 0 ? (
              <p className="text-xs text-drasi-text-secondary">Applying this definition changes nothing.</p>
            ) : (
              <ul className="space-y-1 text-xs text-drasi-text-primary">
                {lines.map((line, index) => <li key={index}>{line}</li>)}
              </ul>
            )
          ) : (
            <p className="text-xs text-drasi-text-secondary">Preview to see what applying this definition adds, changes and removes.</p>
          )}
          {preview && lines && (
            <p className="text-[10px] text-drasi-text-secondary">
              From revision {preview.change.fromRevision}. Applying is refused if the instance changes first.
            </p>
          )}

          {failure && (
            <div role="alert" className="p-2 rounded-lg bg-drasi-error/10 border border-drasi-error/30 space-y-2">
              <div className="flex items-start gap-2 text-xs text-drasi-error">
                <AlertTriangle size={14} className="shrink-0 mt-0.5" />
                <span>{failure.message}</span>
              </div>
              {failure.issues.length > 0 && (
                <ul className="text-[11px] text-drasi-text-primary space-y-1">
                  {failure.issues.map((issue, index) => (
                    <li key={index}>
                      <button className="text-left hover:underline" onClick={() => reveal(issue)}>
                        <span className="font-mono text-drasi-text-secondary">{issue.location}</span>: {issue.message}
                      </button>
                    </li>
                  ))}
                </ul>
              )}
            </div>
          )}

          {(failure?.decisions || keepData || eraseData || retire) && (
            <div className="space-y-2">
              <div className="text-[10px] font-semibold text-drasi-text-secondary uppercase tracking-wider">Removed components' data</div>
              <input className="field-input !py-1 text-xs" placeholder="Keep the data of (names, comma-separated)" value={keepData} onChange={(event) => setKeepData(event.target.value)} />
              <input className="field-input !py-1 text-xs" placeholder="Erase the data of (names, comma-separated)" value={eraseData} onChange={(event) => setEraseData(event.target.value)} />
              <label className="flex items-center gap-2 text-xs text-drasi-text-primary">
                <input type="checkbox" checked={retire} onChange={(event) => setRetire(event.target.checked)} />
                Retire the recovery state this change removes
              </label>
            </div>
          )}
        </aside>
      </div>

      <div className="flex-shrink-0 border-t border-drasi-border p-4 flex items-center justify-between">
        <button onClick={onClose} className="action-btn-ghost">Close</button>
        <div className="flex gap-2">
          <button onClick={() => void runPreview()} disabled={busy || loading} className="action-btn-ghost flex items-center gap-2 disabled:opacity-50">
            <Eye size={16} /> Preview
          </button>
          <button onClick={() => void apply()} disabled={busy || loading} className="action-btn-primary flex items-center gap-2 disabled:opacity-50">
            {busy ? <Loader2 size={16} className="animate-spin" /> : <Send size={16} />} Apply
          </button>
        </div>
      </div>
    </div>
  );
}
