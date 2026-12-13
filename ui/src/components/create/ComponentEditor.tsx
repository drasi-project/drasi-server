import { useMemo, useState } from "react";
import yaml from "js-yaml";
import { AlertTriangle, FileText, FormInput, Loader2, Plus, Save, X } from "lucide-react";
import type { RJSFSchema } from "@rjsf/utils";
import {
  SECTION_NOUN,
  createComponent,
  replaceComponent,
  toApiError,
  type ComponentEntry,
  type InputEntry,
  type Issue,
  type Section,
} from "@/api/definition";
import type { GraphComponent } from "@/hooks/useGraph";
import type { DefinitionSchema } from "@/hooks/useDefinitionSchema";
import { entrySchema, locateIssues } from "@/utils/definitionSchema";
import { extractUiSchema } from "@/utils/uiSchemaMapper";
import { SECTION_COLORS } from "@/utils/graph";
import SchemaConfigForm from "./SchemaConfigForm";
import YamlConfigEditor from "./YamlConfigEditor";

/** What the editor edits: a new component of a section, or an existing one. */
export type EditorTarget =
  | {
      mode: "create";
      section: Section;
      kind?: string;
      /** A proposed name and entry, which the user reviews before it is added. */
      name?: string;
      entry?: ComponentEntry;
      /** Settings the form shows even though the proposed entry leaves them to the user. */
      settings?: string[];
      /** Why the entry is proposed and what the user still has to choose. */
      note?: string;
    }
  | { mode: "edit"; component: GraphComponent };

interface ComponentEditorProps {
  instanceId: string;
  target: EditorTarget;
  components: GraphComponent[];
  schema: DefinitionSchema;
  onClose: () => void;
  onSaved: (message: string) => void;
}

/** The sections whose components read inputs. */
const HAS_INPUTS = new Set<Section>(["continuousModels", "reactions"]);

/** The entry fields the form edits; every other field is kept as written. */
const FORM_FIELDS = new Set(["kind", "description", "config", "inputs", "autoStart", "id", "version"]);

function inputText(input: InputEntry): string {
  return typeof input === "string" ? input : `${input.from}${input.port ? `.${input.port}` : ""} (settings)`;
}

/**
 * Creates or edits one component: its name, kind, inputs and the `config`
 * its kind's schema describes, or its whole entry as YAML. The Server's
 * problems are shown at the fields they name.
 */
export default function ComponentEditor({ instanceId, target, components, schema, onClose, onSaved }: ComponentEditorProps) {
  const existing = target.mode === "edit" ? target.component : undefined;
  const proposed = target.mode === "create" ? target : undefined;
  const initial = existing?.entry ?? proposed?.entry;
  const section = existing?.section ?? (target.mode === "create" ? target.section : "sources");
  const [name, setName] = useState(existing?.name ?? proposed?.name ?? "");
  const [kind, setKind] = useState(initial?.kind ?? proposed?.kind ?? "");
  const [description, setDescription] = useState(initial?.description ?? "");
  const [inputs, setInputs] = useState<InputEntry[]>(initial?.inputs ?? []);
  const [autoStart, setAutoStart] = useState<boolean | undefined>(initial?.autoStart);
  const [config, setConfig] = useState<Record<string, unknown>>((initial?.config as Record<string, unknown>) ?? {});
  const kept = useMemo(
    () => Object.fromEntries(Object.entries(existing?.entry ?? {}).filter(([field]) => !FORM_FIELDS.has(field))),
    [existing],
  );
  const [mode, setMode] = useState<"form" | "yaml">("form");
  const [entryYaml, setEntryYaml] = useState("");
  const [yamlError, setYamlError] = useState<string | null>(null);
  const [newInput, setNewInput] = useState("");
  const [saving, setSaving] = useState(false);
  const [issues, setIssues] = useState<Issue[]>([]);
  const [failure, setFailure] = useState<{ message: string } | null>(null);
  const [directive, setDirective] = useState<"" | "replace" | "restart">("");

  const kinds = schema.kindsFor(section);
  // The form edits literal values; a reference (`${env:...}`) is written in Entry YAML.
  const configSchema = useMemo(
    () => (kind ? (schema.configSchema(kind) as RJSFSchema | undefined) : undefined),
    [kind, schema],
  );
  // The settings the form shows: the required ones and those the entry sets,
  // or every setting the kind has.
  const [allSettings, setAllSettings] = useState(false);
  const [setKeys] = useState(() => new Set([
    ...Object.keys((initial?.config as object | undefined) ?? {}),
    ...(proposed?.settings ?? []),
  ]));
  const formSchema = useMemo(() => {
    if (!configSchema || allSettings) return configSchema;
    const required = new Set((configSchema.required as string[] | undefined) ?? []);
    const properties = Object.fromEntries(
      Object.entries((configSchema.properties ?? {}) as Record<string, unknown>)
        .filter(([key]) => required.has(key) || setKeys.has(key)),
    );
    return { ...configSchema, properties } as RJSFSchema;
  }, [configSchema, allSettings, setKeys]);
  const hiddenSettings = Object.keys((configSchema?.properties ?? {}) as object).length
    - Object.keys((formSchema?.properties ?? {}) as object).length;
  const uiSchema = useMemo(() => {
    const ui = configSchema ? extractUiSchema(configSchema as Record<string, unknown>) : {};
    const properties = (configSchema?.properties ?? {}) as Record<string, unknown>;
    if ("query" in properties) ui.query = { "ui:widget": "textarea", ...(ui.query as object) };
    return ui;
  }, [configSchema]);
  const located = useMemo(() => locateIssues(issues, section, name), [issues, section, name]);
  const producers = components.filter((component) =>
    component.name !== name && (component.section === "sources" || component.section === "continuousModels"));

  const entry = (): ComponentEntry => {
    const value: ComponentEntry = { ...kept, kind };
    if (existing?.entry.version) value.version = existing.entry.version;
    if (description) value.description = description;
    if (Object.keys(config).length > 0) value.config = config;
    if (inputs.length > 0) value.inputs = inputs;
    if (autoStart !== undefined) value.autoStart = autoStart;
    return value;
  };

  const fromYaml = (text: string): ComponentEntry | null => {
    try {
      const parsed = yaml.load(text);
      if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) throw new Error("The entry is a map of its fields.");
      setYamlError(null);
      return parsed as ComponentEntry;
    } catch (error) {
      setYamlError(error instanceof Error ? error.message : String(error));
      return null;
    }
  };

  const switchMode = (next: "form" | "yaml") => {
    if (next === mode) return;
    if (next === "yaml") {
      setEntryYaml(yaml.dump(entry(), { noRefs: true }));
    } else {
      const parsed = fromYaml(entryYaml);
      if (!parsed) return;
      setKind(String(parsed.kind ?? ""));
      setDescription(parsed.description ?? "");
      setInputs(parsed.inputs ?? []);
      setAutoStart(parsed.autoStart);
      setConfig((parsed.config as Record<string, unknown>) ?? {});
    }
    setMode(next);
  };

  const save = async () => {
    const value = mode === "yaml" ? fromYaml(entryYaml) : entry();
    if (!value) return;
    if (!name.trim()) {
      setIssues([{ location: `${section}.`, message: "A component needs a name." }]);
      return;
    }
    setSaving(true);
    setIssues([]);
    setFailure(null);
    try {
      const result = existing
        ? await replaceComponent(instanceId, section, name, value, directive ? { [directive]: true } : {})
        : await createComponent(instanceId, section, name.trim(), value);
      onSaved(`${existing ? "Updated" : "Created"} ${SECTION_NOUN[section]} ${name} (revision ${result.revision})`);
    } catch (error) {
      const apiError = toApiError(error);
      setIssues(apiError.issues);
      setFailure({ message: apiError.message });
    } finally {
      setSaving(false);
    }
  };

  const accent = SECTION_COLORS[existing?.query ? "query" : section];
  const fieldError = (field: string) => located.fields[field]?.join("; ");

  return (
    <div className="fixed right-0 top-0 h-full w-[520px] bg-drasi-surface border-l border-drasi-border z-50 flex flex-col animate-slide-in-right">
      <div className="flex-shrink-0 border-b border-drasi-border p-4" style={{ borderTopColor: accent, borderTopWidth: 2 }}>
        <div className="flex items-center justify-between">
          <div>
            <h2 className="text-lg font-bold text-drasi-text-primary">
              {existing ? `Edit ${existing.name}` : `New ${SECTION_NOUN[section]}`}
            </h2>
            <p className="text-xs text-drasi-text-secondary">
              {existing ? "Replaces this component's definition entry" : `Adds a component under \`${section}\``}
            </p>
          </div>
          <button onClick={onClose} aria-label="Close" className="p-1.5 rounded-lg hover:bg-drasi-card text-drasi-text-secondary">
            <X size={18} />
          </button>
        </div>
        <div className="mt-3 flex items-center gap-1 bg-drasi-bg border border-drasi-border rounded-lg p-0.5 w-fit">
          {(["form", "yaml"] as const).map((option) => (
            <button
              key={option}
              type="button"
              onClick={() => switchMode(option)}
              className={`flex items-center gap-1 px-2 py-1 rounded-md text-[11px] font-medium ${
                mode === option ? "bg-drasi-card text-drasi-text-primary shadow-sm" : "text-drasi-text-secondary"
              }`}
            >
              {option === "form" ? <FormInput size={12} /> : <FileText size={12} />}
              {option === "form" ? "Form" : "Entry YAML"}
            </button>
          ))}
        </div>
      </div>

      <div className="flex-1 overflow-y-auto p-4 space-y-4">
        {proposed?.note && (
          <p className="text-[11px] text-drasi-text-secondary bg-drasi-bg border border-drasi-border rounded-lg p-2">
            {proposed.note}
          </p>
        )}
        <Field label="Name" error={fieldError("name")}>
          <input
            value={name}
            onChange={(event) => setName(event.target.value)}
            disabled={!!existing}
            placeholder={`my-${SECTION_NOUN[section].replace(" ", "-")}`}
            className="field-input"
          />
        </Field>

        {mode === "yaml" ? (
          <div className="space-y-2">
            {schema.schema && (
              <YamlConfigEditor
                schema={entrySchema(schema.schema)}
                path={`entry-${section}-${name || "new"}.yaml`}
                value={entryYaml}
                height="420px"
                onChange={(text) => {
                  setEntryYaml(text);
                  fromYaml(text);
                }}
              />
            )}
            {yamlError && <p className="text-[11px] text-drasi-error">{yamlError}</p>}
          </div>
        ) : (
          <>
            <Field label="Kind" error={fieldError("kind")}>
              {existing ? (
                <div className="text-sm font-mono text-drasi-text-primary">{kind}</div>
              ) : (
                <select
                  value={kind}
                  onChange={(event) => {
                    setKind(event.target.value);
                    setConfig({});
                  }}
                  className="field-input"
                >
                  <option value="">Select a kind…</option>
                  <optgroup label={`${SECTION_NOUN[section]} kinds`}>
                    {kinds.filter((option) => option.sectionKnown).map((option) => (
                      <option key={option.kind} value={option.kind}>{option.displayName ?? option.kind}</option>
                    ))}
                  </optgroup>
                  {kinds.some((option) => !option.sectionKnown) && (
                    <optgroup label="Built-in kinds (section not reported)">
                      {kinds.filter((option) => !option.sectionKnown).map((option) => (
                        <option key={option.kind} value={option.kind}>{option.kind}</option>
                      ))}
                    </optgroup>
                  )}
                </select>
              )}
              {kinds.find((option) => option.kind === kind)?.description && (
                <p className="text-[10px] text-drasi-text-secondary mt-1">
                  {kinds.find((option) => option.kind === kind)?.description}
                </p>
              )}
              {kinds.find((option) => option.kind === kind)?.requirements && (
                <p className="text-[10px] font-mono text-drasi-text-secondary mt-1">
                  {kinds.find((option) => option.kind === kind)?.requirements}
                </p>
              )}
            </Field>

            <Field label="Description" error={fieldError("description")}>
              <input value={description} onChange={(event) => setDescription(event.target.value)} className="field-input" />
            </Field>

            {HAS_INPUTS.has(section) && (
              <Field label="Inputs" error={fieldError("inputs")} help="What the component reads, in rank order: a component's name, or name.port for one of its ports.">
                <div className="space-y-1">
                  {inputs.map((input, index) => (
                    <div key={index} className="flex items-center justify-between gap-2 px-2 py-1 rounded bg-drasi-card border border-drasi-border text-xs font-mono">
                      <span className="truncate">{inputText(input)}</span>
                      <button
                        type="button"
                        aria-label={`Remove input ${inputText(input)}`}
                        onClick={() => setInputs(inputs.filter((_, at) => at !== index))}
                        className="text-drasi-text-secondary hover:text-drasi-error"
                      >
                        <X size={12} />
                      </button>
                    </div>
                  ))}
                  <div className="flex gap-1">
                    <input
                      list="component-editor-producers"
                      value={newInput}
                      onChange={(event) => setNewInput(event.target.value)}
                      placeholder="Add an input…"
                      className="field-input flex-1"
                    />
                    <datalist id="component-editor-producers">
                      {producers.map((producer) => <option key={producer.name} value={producer.name} />)}
                    </datalist>
                    <button
                      type="button"
                      disabled={!newInput.trim()}
                      onClick={() => {
                        setInputs([...inputs, newInput.trim()]);
                        setNewInput("");
                      }}
                      className="action-btn-ghost text-xs disabled:opacity-50"
                      aria-label="Add input"
                    >
                      <Plus size={14} />
                    </button>
                  </div>
                </div>
              </Field>
            )}

            <Field label="Start with the instance" error={fieldError("autoStart")}>
              <select
                value={autoStart === undefined ? "" : String(autoStart)}
                onChange={(event) => setAutoStart(event.target.value === "" ? undefined : event.target.value === "true")}
                className="field-input"
              >
                <option value="">Default (the definition's defaults)</option>
                <option value="true">Yes</option>
                <option value="false">No</option>
              </select>
            </Field>

            {kind && (
              <div className="space-y-2">
                <div className="text-[10px] font-semibold text-drasi-text-secondary uppercase tracking-wider">Configuration</div>
                {configSchema && (hiddenSettings > 0 || allSettings) && (
                  <button type="button" className="text-[11px] text-drasi-query hover:underline" onClick={() => setAllSettings(!allSettings)}>
                    {allSettings ? "Show only the required settings and those set" : `Show all settings (${hiddenSettings} more)`}
                  </button>
                )}
                {formSchema ? (
                  <SchemaConfigForm
                    key={allSettings ? "all" : "set"}
                    schema={formSchema}
                    uiSchema={uiSchema}
                    formData={config}
                    onChange={setConfig}
                    extraErrors={located.config}
                  />
                ) : (
                  <p className="text-xs text-drasi-text-secondary">
                    {schema.loading ? "Loading the schema…" : `The Server publishes no settings schema for ${kind}; edit its config in Entry YAML.`}
                  </p>
                )}
              </div>
            )}
          </>
        )}

        {Object.keys(kept).length > 0 && mode === "form" && (
          <p className="text-[10px] text-drasi-text-secondary">
            Also kept as written: {Object.keys(kept).join(", ")}. Edit them in Entry YAML.
          </p>
        )}

        {failure && (
          <div role="alert" className="p-3 rounded-lg bg-drasi-error/10 border border-drasi-error/30 space-y-2">
            <div className="flex items-start gap-2 text-xs text-drasi-error">
              <AlertTriangle size={14} className="shrink-0 mt-0.5" />
              <span>{failure.message}</span>
            </div>
            {located.other.length > 0 && (
              <ul className="text-[11px] text-drasi-text-primary space-y-1">
                {located.other.map((issue, index) => (
                  <li key={index}><span className="font-mono text-drasi-text-secondary">{issue.location}</span>: {issue.message}</li>
                ))}
              </ul>
            )}
            {mode === "yaml" && issues.length > 0 && (
              <ul className="text-[11px] text-drasi-text-primary space-y-1">
                {issues.map((issue, index) => (
                  <li key={index}><span className="font-mono text-drasi-text-secondary">{issue.location}</span>: {issue.message}</li>
                ))}
              </ul>
            )}
          </div>
        )}
      </div>

      {existing && (
        <div className="flex-shrink-0 border-t border-drasi-border px-4 pt-3">
          <Field label="When saved">
            <select
              value={directive}
              onChange={(event) => setDirective(event.target.value as "" | "replace" | "restart")}
              className="field-input"
            >
              <option value="">Apply the change as planned</option>
              <option value="replace">Recreate the component (replace), even if unchanged</option>
              <option value="restart">Restart the component without reconstruction</option>
            </select>
          </Field>
        </div>
      )}
      <div className="flex-shrink-0 border-t border-drasi-border p-4 flex items-center justify-between">
        <button onClick={onClose} className="action-btn-ghost">Cancel</button>
        <button
          onClick={() => void save()}
          disabled={saving || !kind || (mode === "yaml" && !!yamlError)}
          className="action-btn-primary flex items-center gap-2 disabled:opacity-50 disabled:cursor-not-allowed"
        >
          {saving ? <Loader2 size={16} className="animate-spin" /> : <Save size={16} />}
          {saving ? "Saving…" : existing ? "Save" : "Create"}
        </button>
      </div>
    </div>
  );
}

function Field({ label, error, help, children }: { label: string; error?: string; help?: string; children: React.ReactNode }) {
  return (
    <div className="space-y-1">
      <div className="text-xs font-medium text-drasi-text-secondary uppercase tracking-wider">{label}</div>
      {children}
      {error ? <p className="text-[11px] text-drasi-error">{error}</p> : help ? <p className="text-[10px] text-drasi-text-secondary">{help}</p> : null}
    </div>
  );
}
