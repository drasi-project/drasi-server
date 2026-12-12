/** The name of the graph definition schema among the combined schema's definitions. */
export const GRAPH_DEFINITION = 'GraphDefinition';

/**
 * The schema of a Drasi YAML file: a Server configuration file (it has
 * `apiVersion`), whose instances' inline `definition`s are graph definitions,
 * or a graph definition file of its own (`definitionFile`).
 */
export function buildDrasiSchema(openapi: any, definitionSchema: any) {
  const definitions = convertSchemaRefs(normalizeOpenApiSchemas(openapi?.components?.schemas ?? {}));
  ensureConfigValueSchema(definitions);
  if (!definitions.DrasiServerConfig || !definitions.DrasiLibInstanceConfig) {
    throw new Error('Server OpenAPI must include DrasiServerConfig and DrasiLibInstanceConfig.');
  }
  if (!definitionSchema || typeof definitionSchema !== 'object' || !definitionSchema.properties) {
    throw new Error('The definition schema is not a JSON Schema.');
  }
  const { $schema: _schema, definitions: source, ...graphDefinition } = definitionSchema;
  const graphDefinitions = JSON.parse(JSON.stringify(source ?? {}));
  admitConfigReferences(graphDefinitions);
  for (const name of Object.keys(graphDefinitions ?? {})) {
    if (definitions[name]) {
      throw new Error(`The definition schema's \`${name}\` is also a Server schema.`);
    }
  }
  const instance = definitions.DrasiLibInstanceConfig;
  definitions.DrasiLibInstanceConfig = {
    ...instance,
    properties: {
      ...instance.properties,
      definition: { $ref: `#/definitions/${GRAPH_DEFINITION}` },
    },
  };
  const all = { ...definitions, ...graphDefinitions, [GRAPH_DEFINITION]: graphDefinition };
  return {
    $schema: 'http://json-schema.org/draft-07/schema#',
    if: { type: 'object', required: ['apiVersion'] },
    then: { $ref: '#/definitions/DrasiServerConfig' },
    else: { $ref: `#/definitions/${GRAPH_DEFINITION}` },
    definitions: permitUnresolved(all, all),
  };
}

/** A reference to a schema the document does not have accepts any value instead of failing the whole schema. */
function permitUnresolved(value: any, definitions: Record<string, any>): any {
  if (Array.isArray(value)) {
    return value.map((entry) => permitUnresolved(entry, definitions));
  }
  if (!value || typeof value !== 'object') {
    return value;
  }
  if (typeof value.$ref === 'string' && value.$ref.startsWith('#/definitions/') &&
      !(value.$ref.slice('#/definitions/'.length) in definitions)) {
    return {};
  }
  return Object.fromEntries(Object.entries(value).map(([key, entry]) => [key, permitUnresolved(entry, definitions)]));
}

/**
 * The `config` schema of each component kind in a definition schema, from
 * its `ComponentEntry` branches (`if kind = K then config: S`).
 */
export function componentKinds(schema: any): Map<string, any> {
  const kinds = new Map<string, any>();
  const entry = schema?.definitions?.ComponentEntry;
  for (const branch of entry?.allOf ?? []) {
    const kind = branch?.if?.properties?.kind?.const;
    const config = branch?.then?.properties?.config;
    if (typeof kind === 'string' && config) {
      kinds.set(kind, config);
    }
  }
  return kinds;
}

function normalizeOpenApiSchemas(value: any): any {
  return normalizeOpenApiSchemasInner(value, new WeakMap());
}

function normalizeOpenApiSchemasInner(value: any, cache: WeakMap<object, any>): any {
  if (Array.isArray(value)) {
    return value.map((entry) => normalizeOpenApiSchemasInner(entry, cache));
  }
  if (!value || typeof value !== 'object') {
    return value;
  }
  const cached = cache.get(value);
  if (cached) {
    return cached;
  }
  const result: Record<string, any> = {};
  cache.set(value, result);
  for (const [key, entry] of Object.entries(value)) {
    if (key === 'nullable') {
      continue;
    }
    result[key] = normalizeOpenApiSchemasInner(entry, cache);
  }

  if (result.$ref && Object.keys(result).length > 1) {
    return {
      allOf: [{ $ref: result.$ref }, ...Object.entries(result).filter(([k]) => k !== '$ref').map(([, v]) => v)],
    };
  }

  // Unwrap single-element allOf that contains only a $ref (leftover from nullable stripping)
  if (result.allOf && Array.isArray(result.allOf) && result.allOf.length === 1
      && Object.keys(result).length === 1) {
    const inner = result.allOf[0];
    if (inner && typeof inner === 'object' && inner.$ref && Object.keys(inner).length === 1) {
      return inner;
    }
  }

  return result;
}

function convertSchemaRefs(value: any): any {
  return convertSchemaRefsInner(value, new WeakMap());
}

function convertSchemaRefsInner(value: any, cache: WeakMap<object, any>): any {
  if (Array.isArray(value)) {
    return value.map((entry) => convertSchemaRefsInner(entry, cache));
  }
  if (!value || typeof value !== 'object') {
    return value;
  }
  const cached = cache.get(value);
  if (cached) {
    return cached;
  }
  const result: Record<string, any> = {};
  cache.set(value, result);
  for (const [key, entry] of Object.entries(value)) {
    if (key === '$ref' && typeof entry === 'string') {
      result[key] = entry.replace('#/components/schemas/', '#/definitions/');
      continue;
    }
    result[key] = convertSchemaRefsInner(entry, cache);
  }
  return result;
}

/**
 * A Server setting (`host`, `port`, `logLevel`, ...) is a literal, `${VAR}` /
 * `${VAR:-default}`, or `{kind: EnvironmentVariable, name, default}`. The
 * Server's OpenAPI document names the schema without defining it.
 */
function ensureConfigValueSchema(definitions: Record<string, any>) {
  if (definitions.ConfigValue) {
    return;
  }
  definitions.ConfigValue = {
    anyOf: [
      { type: ['string', 'integer', 'number', 'boolean'] },
      {
        type: 'object',
        properties: {
          kind: { const: 'EnvironmentVariable' },
          name: { type: 'string' },
          default: { type: 'string' },
        },
        required: ['kind', 'name'],
        additionalProperties: false,
      },
    ],
  };
}

/** A DrasiLib reference (`${env:...}`, `${secret:...}`, `${param:...}`, ...). */
export const REFERENCE = {
  type: 'string',
  pattern: '(^|[^$])\\$\\{(env-json|env|secret-json|secret|param|definition):',
};

/**
 * Inside a plugin's `config` a reference may be the value of any field, at
 * any depth; DrasiLib resolves and converts it before the plugin validates.
 */
function admitReferences(schema: any): any {
  if (!schema || typeof schema !== 'object' || Array.isArray(schema)) {
    return schema;
  }
  const result: Record<string, any> = { ...schema };
  const wrap = (sub: any) => (sub && typeof sub === 'object' ? { anyOf: [admitReferences(sub), REFERENCE] } : sub);
  if (result.properties) {
    result.properties = Object.fromEntries(Object.entries(result.properties).map(([key, sub]) => [key, wrap(sub)]));
  }
  if (result.items && !Array.isArray(result.items)) {
    result.items = wrap(result.items);
  }
  if (result.additionalProperties && typeof result.additionalProperties === 'object') {
    result.additionalProperties = wrap(result.additionalProperties);
  }
  for (const key of ['anyOf', 'oneOf', 'allOf']) {
    if (Array.isArray(result[key])) {
      result[key] = result[key].map(admitReferences);
    }
  }
  return result;
}

/** Applies `admitReferences` to the `config` of every kind branch of the definition schema. */
function admitConfigReferences(definitions: Record<string, any>) {
  for (const definition of Object.values(definitions)) {
    for (const branch of definition?.allOf ?? []) {
      const config = branch?.then?.properties?.config;
      if (config) {
        branch.then.properties.config = admitReferences(config);
      }
    }
  }
}
