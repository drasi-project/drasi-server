import * as yaml from 'yaml';

const DRASI_API_PREFIX = 'drasi.io/';

/** The top-level keys of a graph definition. */
export const DEFINITION_KEYS = [
  'version', 'parameters', 'instance', 'defaults', 'stateStores', 'secretStores', 'identityProviders',
  'sources', 'bootstrapProviders', 'continuousModels', 'reactions', 'services',
];

/** The sections of a graph definition that hold components, and their Server collections. */
export const COMPONENT_SECTIONS: Record<string, string> = {
  sources: 'sources',
  bootstrapProviders: 'bootstrap-providers',
  continuousModels: 'continuous-models',
  reactions: 'reactions',
  services: 'services',
};

function documents(text: string): unknown[] {
  try {
    return yaml.parseAllDocuments(text).map((doc) => doc.toJS());
  } catch {
    return [];
  }
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === 'object' && !Array.isArray(value);
}

/**
 * Parses a YAML document and extracts the API version from a top-level
 * `apiVersion` field that starts with `drasi.io/`.
 * Returns the version segment (e.g. `"v1"`) or `undefined` if not found.
 */
export function parseDrasiApiVersion(text: string): string | undefined {
  for (const obj of documents(text)) {
    if (isRecord(obj) && typeof obj.apiVersion === 'string' && obj.apiVersion.startsWith(DRASI_API_PREFIX)) {
      return obj.apiVersion.slice(DRASI_API_PREFIX.length);
    }
  }
  return undefined;
}

/** Whether a parsed document is a graph definition: `version` and only definition keys. */
export function isGraphDefinition(obj: unknown): obj is Record<string, unknown> {
  return isRecord(obj) && obj.version !== undefined &&
    Object.keys(obj).every((key) => DEFINITION_KEYS.includes(key));
}

/**
 * Checks whether a YAML text is a Drasi file: a Server configuration file
 * (a top-level `apiVersion` starting with `drasi.io/`) or a graph definition
 * file.
 */
export function isDrasiYaml(text: string): boolean {
  return parseDrasiApiVersion(text) !== undefined || documents(text).some(isGraphDefinition);
}
