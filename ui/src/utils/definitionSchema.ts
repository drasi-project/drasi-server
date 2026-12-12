import type { ErrorSchema } from "@rjsf/utils";
import { isNode, parseDocument } from "yaml";
import { issueField, type Issue, type Section } from "../api/definition.ts";

/** A DrasiLib reference (`${env:...}`, `${secret:...}`, `${param:...}`, ...). */
export const REFERENCE = {
  type: "string",
  pattern: "(^|[^$])\\$\\{(env-json|env|secret-json|secret|param|definition):",
};

type Schema = Record<string, unknown>;

/**
 * Inside a plugin's `config` a reference may be the value of any field, at
 * any depth; DrasiLib resolves and converts it before the plugin validates.
 */
export function admitReferences(schema: Schema): Schema {
  const result: Schema = { ...schema };
  const wrap = (sub: unknown) =>
    sub && typeof sub === "object" && !Array.isArray(sub) ? { anyOf: [admitReferences(sub as Schema), REFERENCE] } : sub;
  if (result.properties && typeof result.properties === "object") {
    result.properties = Object.fromEntries(
      Object.entries(result.properties as Schema).map(([key, sub]) => [key, wrap(sub)]),
    );
  }
  if (result.items && typeof result.items === "object" && !Array.isArray(result.items)) {
    result.items = wrap(result.items);
  }
  if (result.additionalProperties && typeof result.additionalProperties === "object") {
    result.additionalProperties = wrap(result.additionalProperties);
  }
  for (const key of ["anyOf", "oneOf", "allOf"]) {
    if (Array.isArray(result[key])) result[key] = (result[key] as Schema[]).map(admitReferences);
  }
  return result;
}

/**
 * The schema of the literal values of a kind's `config`, which a form
 * edits. The served schema writes a position that takes a reference as
 * `if <reference> then <reference text> else <value>`, with the position's
 * annotations (title, description, default, `x-ui:*`) beside them: this
 * takes the `else` schema there, with those annotations, at every depth, so
 * that `type`, `items` and `properties` are where a form reads them. A
 * reference is written in the entry's YAML.
 */
export function literalSchema(schema: Schema): Schema {
  let result: Schema = { ...schema };
  const condition = result.if as Schema | undefined;
  if (condition && typeof condition === "object" && condition.type === "string" &&
      typeof condition.pattern === "string" && result.else && typeof result.else === "object") {
    const { if: _if, then: _then, else: value, ...annotations } = result;
    result = { ...(value as Schema), ...annotations };
  }
  const literal = (sub: unknown) =>
    sub && typeof sub === "object" && !Array.isArray(sub) ? literalSchema(sub as Schema) : sub;
  for (const key of ["properties", "patternProperties"]) {
    if (result[key] && typeof result[key] === "object") {
      result[key] = Object.fromEntries(
        Object.entries(result[key] as Schema).map(([name, sub]) => [name, literal(sub)]),
      );
    }
  }
  if (Array.isArray(result.items)) {
    result.items = (result.items as unknown[]).map(literal);
  } else {
    result.items = literal(result.items);
  }
  result.additionalProperties = literal(result.additionalProperties);
  for (const key of ["anyOf", "oneOf", "allOf"]) {
    if (Array.isArray(result[key])) result[key] = (result[key] as unknown[]).map(literal);
  }
  for (const key of ["items", "additionalProperties"]) {
    if (result[key] === undefined) delete result[key];
  }
  return result;
}

/** The definition schema, with references admitted in every kind's `config`. */
export function editorDefinitionSchema(schema: Schema): Schema {
  const copy = JSON.parse(JSON.stringify(schema)) as Schema;
  for (const definition of Object.values((copy.definitions ?? {}) as Record<string, Schema>)) {
    for (const branch of (definition.allOf ?? []) as Schema[]) {
      const then = branch.then as { properties?: { config?: Schema } } | undefined;
      if (then?.properties?.config) then.properties.config = admitReferences(then.properties.config);
    }
  }
  return copy;
}

/** The schema of one component entry, for an editor of that entry alone. */
export function entrySchema(schema: Schema): Schema {
  const editor = editorDefinitionSchema(schema);
  return { $ref: "#/definitions/ComponentEntry", definitions: editor.definitions };
}

/** The path of a location relative to an entry: `config.port`, `inputs[0]` → `["config", "port"]`, `["inputs", 0]`. */
export function fieldPath(field: string): (string | number)[] {
  const path: (string | number)[] = [];
  for (const part of field.split(".").filter(Boolean)) {
    const match = /^([^[]*)((?:\[\d+\])*)$/.exec(part);
    if (!match) {
      path.push(part);
      continue;
    }
    if (match[1]) path.push(match[1]);
    for (const index of match[2].matchAll(/\[(\d+)\]/g)) path.push(Number(index[1]));
  }
  return path;
}

/** A component's problems, split by where its editor shows them. */
export interface LocatedIssues {
  /** Problems in `config`, at their field, for the config form. */
  config: ErrorSchema;
  /** Problems of the entry's own fields (`kind`, `inputs`, ...), by field. */
  fields: Record<string, string[]>;
  /** Problems the editor cannot place on a field, with their location. */
  other: Issue[];
}

export function locateIssues(issues: Issue[], section: Section, name: string): LocatedIssues {
  const located: LocatedIssues = { config: {}, fields: {}, other: [] };
  for (const issue of issues) {
    const field = issueField(issue, section, name);
    if (field === undefined || field === "") {
      located.other.push(issue);
      continue;
    }
    const path = fieldPath(field);
    if (path[0] === "config" && path.length > 1) {
      let node = located.config as Record<string, unknown>;
      for (const segment of path.slice(1)) {
        const key = String(segment);
        node[key] ??= {};
        node = node[key] as Record<string, unknown>;
      }
      node.__errors = [...((node.__errors as string[] | undefined) ?? []), issue.message];
      continue;
    }
    const key = String(path[0]);
    located.fields[key] = [...(located.fields[key] ?? []), issue.message];
  }
  return located;
}

/** The text range of a location the Server reports, in a YAML definition. */
export function locationRange(text: string, location: string): [number, number] | undefined {
  const document = parseDocument(text);
  const path = fieldPath(location);
  for (let length = path.length; length > 0; length--) {
    const node = document.getIn(path.slice(0, length), true);
    if (isNode(node) && node.range) return [node.range[0], node.range[1]];
  }
  return undefined;
}
