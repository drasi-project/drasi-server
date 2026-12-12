import { useMemo, useState } from "react";
import { Plus, Search, X } from "lucide-react";
import { SECTIONS, SECTION_NOUN, type Section } from "@/api/definition";
import type { DefinitionSchema } from "@/hooks/useDefinitionSchema";
import { SECTION_COLORS } from "@/utils/graph";

interface ComponentsPanelProps {
  schema: DefinitionSchema;
  onStartCreate: (section: Section, kind?: string) => void;
}

/** The kinds this instance's Server registered, by section, to add a component of. */
export default function ComponentsPanel({ schema, onStartCreate }: ComponentsPanelProps) {
  const [filter, setFilter] = useState("");
  const sections = useMemo(() => SECTIONS.map((section) => ({
    section,
    kinds: schema.kindsFor(section).filter((option) => option.sectionKnown && (
      !filter || option.kind.includes(filter) || option.displayName?.toLowerCase().includes(filter.toLowerCase()))),
  })), [schema, filter]);

  return (
    <div className="p-3 space-y-3">
      <div className="relative">
        <Search size={12} className="absolute left-2 top-1/2 -translate-y-1/2 text-drasi-text-secondary" />
        <input
          value={filter}
          onChange={(event) => setFilter(event.target.value)}
          placeholder="Filter kinds…"
          className="field-input !pl-7 !py-1 text-xs"
        />
        {filter && (
          <button className="absolute right-2 top-1/2 -translate-y-1/2" aria-label="Clear filter" onClick={() => setFilter("")}>
            <X size={12} />
          </button>
        )}
      </div>
      {schema.error && <p role="alert" className="text-xs text-drasi-error">{schema.error}</p>}
      {schema.loading && <p className="text-xs text-drasi-text-secondary">Loading kinds…</p>}
      <p className="text-[10px] text-drasi-text-secondary">
        The kinds the Server's plugins provide. DrasiLib's built-in kinds are in the kind list of a new component and in the definition editor.
      </p>
      {sections.map(({ section, kinds }) => (
        <div key={section} className="space-y-1">
          <div className="flex items-center justify-between">
            <span className="text-[10px] font-semibold uppercase tracking-wider" style={{ color: SECTION_COLORS[section] }}>
              {SECTION_NOUN[section]}s
            </span>
            <button className="text-[10px] text-drasi-text-secondary hover:text-drasi-text-primary flex items-center gap-1" onClick={() => onStartCreate(section)}>
              <Plus size={10} /> New {SECTION_NOUN[section]}
            </button>
          </div>
          {kinds.length === 0 ? (
            <p className="text-[11px] text-drasi-text-secondary italic">No kind registered</p>
          ) : (
            <ul className="space-y-1">
              {kinds.map((option) => (
                <li key={option.kind}>
                  <button
                    className="w-full text-left px-2 py-1.5 rounded-lg bg-drasi-card border border-drasi-border hover:border-drasi-text-secondary"
                    onClick={() => onStartCreate(section, option.kind)}
                    title={[option.description, option.requirements].filter(Boolean).join("\n") || undefined}
                  >
                    <div className="text-xs text-drasi-text-primary truncate">{option.displayName ?? option.kind}</div>
                    {option.displayName && <div className="text-[10px] font-mono text-drasi-text-secondary truncate">{option.kind}</div>}
                  </button>
                </li>
              ))}
            </ul>
          )}
        </div>
      ))}
    </div>
  );
}
