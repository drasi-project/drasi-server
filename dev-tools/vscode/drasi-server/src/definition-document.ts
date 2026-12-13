import * as yaml from 'yaml';
import { COMPONENT_SECTIONS, isGraphDefinition } from './drasi-yaml';

/** Character offsets in the YAML text. */
export interface TextRange {
  start: number;
  end: number;
}

/** One component of a graph definition in a YAML file. */
export interface DefinitionEntry {
  /** The definition section, for example `continuousModels`. */
  section: string;
  /** The Server collection of that section, for example `bootstrap-providers`. */
  collection: string;
  name: string;
  entry: Record<string, unknown>;
  /** The instance the definition names (`instance.id`), if it does. */
  instanceId?: string;
  range: TextRange;
}

/**
 * A graph definition in a YAML file: a definition document, or one inline
 * `definition` of a Server configuration document's `instances`.
 */
export interface DefinitionBlock {
  /** The definition as YAML text, as the definition endpoints take it. */
  text: string;
  instanceId?: string;
  range: TextRange;
  entries: DefinitionEntry[];
  /** Where the definition is in its document, to locate a problem the Server reports. */
  document: yaml.Document.Parsed;
  path: (string | number)[];
}

function nodeRange(node: unknown): TextRange {
  const range = yaml.isNode(node) ? node.range : undefined;
  return { start: range?.[0] ?? 0, end: range?.[1] ?? 0 };
}

function block(document: yaml.Document.Parsed, path: (string | number)[]): DefinitionBlock | undefined {
  const node = path.length === 0 ? document.contents : document.getIn(path, true);
  if (!yaml.isMap(node)) {
    return undefined;
  }
  const definition = node.toJS(document) as Record<string, any>;
  const instanceId = typeof definition?.instance?.id === 'string' ? definition.instance.id : undefined;
  const entries: DefinitionEntry[] = [];
  for (const [section, collection] of Object.entries(COMPONENT_SECTIONS)) {
    const sectionNode = node.get(section, true);
    if (!yaml.isMap(sectionNode)) {
      continue;
    }
    for (const pair of sectionNode.items) {
      const name = yaml.isScalar(pair.key) ? String(pair.key.value) : String(pair.key);
      const value = pair.value;
      if (!yaml.isMap(value)) {
        continue;
      }
      entries.push({
        section,
        collection,
        name,
        entry: value.toJS(document) as Record<string, unknown>,
        instanceId,
        range: { start: nodeRange(pair.key).start, end: nodeRange(value).end },
      });
    }
  }
  return {
    text: yaml.stringify(definition),
    instanceId,
    range: nodeRange(node),
    entries,
    document,
    path,
  };
}

/** Every graph definition in a YAML text. */
export function findDefinitions(text: string): DefinitionBlock[] {
  const blocks: DefinitionBlock[] = [];
  let documents: yaml.Document.Parsed[];
  try {
    documents = yaml.parseAllDocuments(text) as yaml.Document.Parsed[];
  } catch {
    return blocks;
  }
  for (const document of documents) {
    const value = document.toJS();
    if (isGraphDefinition(value)) {
      const found = block(document, []);
      if (found) {
        blocks.push(found);
      }
      continue;
    }
    if (Array.isArray(value?.instances)) {
      value.instances.forEach((instance: unknown, index: number) => {
        const found = block(document, ['instances', index, 'definition']);
        if (found) {
          blocks.push(found);
        }
      });
    }
  }
  return blocks;
}

/**
 * The path of a location the Server reports in a definition, such as
 * `continuousModels.orders.inputs[0]`.
 */
export function locationPath(location: string): (string | number)[] {
  const path: (string | number)[] = [];
  for (const part of location.split('.').filter(Boolean)) {
    const match = /^([^[]*)((?:\[\d+\])*)$/.exec(part);
    if (!match) {
      path.push(part);
      continue;
    }
    if (match[1]) {
      path.push(match[1]);
    }
    for (const index of match[2].matchAll(/\[(\d+)\]/g)) {
      path.push(Number(index[1]));
    }
  }
  return path;
}

/**
 * The text a location of `definition` points at: the deepest node of the
 * location that the document has, else the whole definition.
 */
export function locate(definition: DefinitionBlock, location: string, base: (string | number)[] = []): TextRange {
  const path = [...base, ...locationPath(location)];
  for (let length = path.length; length > 0; length--) {
    const node = definition.document.getIn([...definition.path, ...path.slice(0, length)], true);
    if (yaml.isNode(node)) {
      return nodeRange(node);
    }
  }
  return definition.range;
}
