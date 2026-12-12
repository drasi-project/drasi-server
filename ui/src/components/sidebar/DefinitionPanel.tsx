import { useRef } from "react";
import { FileCode, Upload } from "lucide-react";
import { SECTIONS, SECTION_NOUN } from "@/api/definition";
import type { Graph } from "@/hooks/useGraph";

interface DefinitionPanelProps {
  instanceId?: string;
  graph: Graph;
  /** Opens the definition editor, with `text` instead of the instance's definition for an import. */
  onOpenEditor: (text?: string) => void;
}

/** The instance's definition at a glance, and the way into its editor. */
export default function DefinitionPanel({ instanceId, graph, onOpenEditor }: DefinitionPanelProps) {
  const fileInput = useRef<HTMLInputElement | null>(null);
  const runtime = graph.runtime;
  return (
    <div className="p-3 space-y-4">
      <div className="space-y-1 text-xs">
        <div className="flex justify-between"><span className="text-drasi-text-secondary">Instance</span><span className="font-mono">{instanceId ?? "—"}</span></div>
        <div className="flex justify-between"><span className="text-drasi-text-secondary">Revision</span><span>{runtime?.revision ?? "—"}</span></div>
        <div className="flex justify-between"><span className="text-drasi-text-secondary">Running</span><span>{runtime ? (runtime.running ? "yes" : "no") : "—"}</span></div>
        <div className="flex justify-between">
          <span className="text-drasi-text-secondary">Running graph</span>
          <span>{runtime ? (runtime.converged ? "matches the definition" : "converging") : "—"}</span>
        </div>
      </div>
      <ul className="space-y-1 text-xs">
        {SECTIONS.map((section) => {
          const count = graph.components.filter((component) => component.section === section).length;
          return (
            <li key={section} className="flex justify-between">
              <span className="text-drasi-text-secondary capitalize">{SECTION_NOUN[section]}s</span>
              <span>{count}</span>
            </li>
          );
        })}
      </ul>
      <div className="space-y-2">
        <button className="action-btn-primary w-full flex items-center justify-center gap-2 text-sm" disabled={!instanceId} onClick={() => onOpenEditor()}>
          <FileCode size={14} /> Edit the definition
        </button>
        <button className="action-btn-ghost w-full flex items-center justify-center gap-2 text-sm" disabled={!instanceId} onClick={() => fileInput.current?.click()}>
          <Upload size={14} /> Import a definition file…
        </button>
        <input
          ref={fileInput}
          type="file"
          accept=".yaml,.yml,.json"
          className="hidden"
          aria-label="Definition file to import"
          onChange={(event) => {
            const file = event.target.files?.[0];
            if (file) void file.text().then((text) => onOpenEditor(text));
            event.target.value = "";
          }}
        />
        <p className="text-[10px] text-drasi-text-secondary">
          An imported definition opens in the editor to be previewed, then merged into this instance or applied as its whole definition.
        </p>
      </div>
    </div>
  );
}
