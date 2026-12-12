import { useCallback, useEffect, useState } from "react";
import {
  getDefinitionSchema,
  kindRequirements,
  listKinds,
  toApiError,
  type KindInfo,
  type Section,
} from "@/api/definition";
import { literalSchema } from "@/utils/definitionSchema";

export interface KindOption {
  kind: string;
  displayName?: string;
  description?: string;
  /** What the kind requires, always or depending on an instance's configuration (`kindRequirements`). */
  requirements?: string;
  /** False when no plugin reports the kind (a built-in kind). */
  sectionKnown: boolean;
}

export interface DefinitionSchema {
  /** The instance's definition schema, with the `config` schema of every registered kind. */
  schema: Record<string, unknown> | null;
  loading: boolean;
  error: string | null;
  /** The kinds a component of `section` can have. */
  kindsFor: (section: Section) => KindOption[];
  /** The schema of the literal values of `kind`'s `config` (`literalSchema`). */
  configSchema: (kind: string) => Record<string, unknown> | undefined;
}

/** The `config` schema of each component kind, from the definition schema's `ComponentEntry` branches. */
export function kindConfigSchemas(schema: Record<string, unknown> | null): Map<string, Record<string, unknown>> {
  const kinds = new Map<string, Record<string, unknown>>();
  const definitions = schema?.definitions as Record<string, { allOf?: unknown[] }> | undefined;
  for (const branch of definitions?.ComponentEntry?.allOf ?? []) {
    const typed = branch as {
      if?: { properties?: { kind?: { const?: unknown } } };
      then?: { properties?: { config?: Record<string, unknown> } };
    };
    const kind = typed.if?.properties?.kind?.const;
    const config = typed.then?.properties?.config;
    if (typeof kind === "string" && config) kinds.set(kind, config);
  }
  return kinds;
}

export function useDefinitionSchema(instanceId?: string): DefinitionSchema {
  const [schema, setSchema] = useState<Record<string, unknown> | null>(null);
  const [kinds, setKinds] = useState<KindInfo[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!instanceId) {
      setSchema(null);
      setLoading(false);
      return;
    }
    let active = true;
    setLoading(true);
    Promise.all([getDefinitionSchema(instanceId), listKinds()])
      .then(([nextSchema, nextKinds]) => {
        if (!active) return;
        setSchema(nextSchema);
        setKinds(nextKinds);
        setError(null);
      })
      .catch((failure) => {
        if (active) setError(toApiError(failure).message);
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [instanceId]);

  const kindsFor = useCallback((section: Section): KindOption[] => {
    const info = new Map(kinds.map((kind) => [kind.kind, kind]));
    return [...kindConfigSchemas(schema).keys()]
      .filter((kind) => {
        const known = info.get(kind)?.section;
        return known === undefined || known === section;
      })
      .sort()
      .map((kind) => ({
        kind,
        displayName: info.get(kind)?.displayName,
        description: info.get(kind)?.description,
        requirements: kindRequirements(info.get(kind)?.capabilities) || undefined,
        sectionKnown: info.has(kind),
      }));
  }, [kinds, schema]);

  // The form edits literal values; a reference is written in Entry YAML.
  const configSchema = useCallback(
    (kind: string) => {
      const config = kindConfigSchemas(schema).get(kind);
      return config ? literalSchema(config) : undefined;
    },
    [schema],
  );

  return { schema, loading, error, kindsFor, configSchema };
}
