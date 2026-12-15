import * as assert from 'assert';
import Ajv from 'ajv';
import { buildDrasiSchema, componentKinds, GRAPH_DEFINITION } from '../../drasi-schema';
import { findDefinitions, locate, locationPath } from '../../definition-document';
import { isDrasiYaml } from '../../drasi-yaml';
import { summarizeChange } from '../../change-summary';

// The parts of a Server's OpenAPI document and an instance's definition schema these tests read.
// Their schema names are the documents' own.
/* eslint-disable @typescript-eslint/naming-convention */
const openapi = {
  components: {
    schemas: {
      DrasiServerConfig: {
        type: 'object',
        properties: {
          apiVersion: { type: 'string', nullable: true },
          instances: { type: 'array', items: { $ref: '#/components/schemas/DrasiLibInstanceConfig' } },
        },
        additionalProperties: false,
      },
      DrasiLibInstanceConfig: {
        type: 'object',
        properties: {
          definition: { type: 'object', nullable: true },
          definitionFile: { type: 'string', nullable: true },
        },
        additionalProperties: false,
      },
    },
  },
};

const definitionSchema = {
  $schema: 'http://json-schema.org/draft-07/schema#',
  type: 'object',
  additionalProperties: false,
  required: ['version'],
  properties: {
    version: { type: 'integer' },
    sources: { type: 'object', additionalProperties: { $ref: '#/definitions/ComponentEntry' } },
    continuousModels: { type: 'object', additionalProperties: { $ref: '#/definitions/ComponentEntry' } },
  },
  definitions: {
    ComponentEntry: {
      type: 'object',
      additionalProperties: false,
      required: ['kind'],
      properties: { kind: { type: 'string' }, inputs: { type: 'array' }, config: { type: ['object', 'null'] } },
      allOf: [{
        if: { properties: { kind: { const: 'drasi.source/mock' } }, required: ['kind'] },
        then: { properties: { config: { type: 'object', additionalProperties: false, properties: { intervalMs: { type: 'integer' } } } } },
      }],
    },
  },
};

const serverConfig = `apiVersion: drasi.io/v1
instances:
  - definition:
      version: 1
      instance: {id: demo}
      sources:
        sensors:
          kind: drasi.source/mock
          config: {intervalMs: 1000}
      continuousModels:
        hot:
          kind: drasi.continuous-model/query
          inputs: [sensors]
          config: {query: MATCH (s) RETURN s}
`;

suite('Graph definitions', () => {
  test('the schema validates a Server configuration and a definition file', () => {
    const schema = buildDrasiSchema(openapi, definitionSchema);
    assert.ok(schema.definitions[GRAPH_DEFINITION]);
    const validate = new Ajv({ strict: false, allErrors: true }).compile(schema);
    assert.ok(validate({ apiVersion: 'drasi.io/v1', instances: [{ definition: { version: 1, sources: { a: { kind: 'drasi.source/mock', config: { intervalMs: 5 } } } } }] }));
    assert.ok(!validate({ apiVersion: 'drasi.io/v1', instances: [{ definition: { version: 1, sources: { a: { kind: 'drasi.source/mock', config: { rate: 5 } } } } }] }));
    assert.ok(validate({ version: 1, sources: { a: { kind: 'drasi.source/mock' } } }));
    assert.ok(!validate({ version: 1, queries: [] }));
    assert.ok(validate({ version: 1, sources: { a: { kind: 'drasi.source/mock', config: { intervalMs: '${env:INTERVAL}' } } } }));
    assert.deepStrictEqual(Array.from(componentKinds(schema).keys()), ['drasi.source/mock']);
  });

  test('Server configuration files and definition files are Drasi files', () => {
    assert.ok(isDrasiYaml(serverConfig));
    assert.ok(isDrasiYaml('version: 1\nsources: {}\n'));
    assert.ok(!isDrasiYaml('version: 1\nname: chart\n'));
    assert.ok(!isDrasiYaml('kind: Deployment\n'));
  });

  test('finds the components of inline and file definitions with their instance', () => {
    const [definition] = findDefinitions(serverConfig);
    assert.strictEqual(definition.instanceId, 'demo');
    assert.deepStrictEqual(definition.entries.map((entry) => [entry.collection, entry.name]), [['sources', 'sensors'], ['continuous-models', 'hot']]);
    assert.deepStrictEqual(definition.entries[1].entry, { kind: 'drasi.continuous-model/query', inputs: ['sensors'], config: { query: 'MATCH (s) RETURN s' } });
    assert.ok(serverConfig.slice(definition.entries[0].range.start).startsWith('sensors:'));
    const [file] = findDefinitions('version: 1\nbootstrapProviders:\n  seed: {kind: drasi.bootstrap-provider/mock}\n');
    assert.strictEqual(file.instanceId, undefined);
    assert.deepStrictEqual(file.entries.map((entry) => entry.collection), ['bootstrap-providers']);
  });

  test('locates a problem the Server reports at its field', () => {
    assert.deepStrictEqual(locationPath('continuousModels.hot.inputs[0]'), ['continuousModels', 'hot', 'inputs', 0]);
    const [definition] = findDefinitions(serverConfig);
    const input = locate(definition, 'continuousModels.hot.inputs[0]');
    assert.strictEqual(serverConfig.slice(input.start, input.end), 'sensors');
    const missing = locate(definition, 'continuousModels.hot.config.nodes');
    assert.ok(serverConfig.slice(missing.start, missing.end).startsWith('{query:'));
  });

  test('summarizes a change by component name', () => {
    const lines = summarizeChange({
      revision: 2, fromRevision: 1, requestId: 'r',
      operations: [
        { op: 'added', record: { record: 'component', id: 'c1', name: 'hot', role: 'continuousModel', kind: 'drasi.continuous-model/query' } },
        { op: 'added', record: { record: 'connection', producer: 's1', outputPort: 'out', subscriber: 'c1', inputPort: 'in' } },
        { op: 'added', record: { record: 'resource', id: 'processing/c1' } },
      ],
    }, new Map([['s1', 'sensors']]));
    assert.deepStrictEqual(lines, [
      'Added continuous model hot (drasi.continuous-model/query)',
      'Connected sensors.out → hot.in',
      'Added 1 derived resource',
    ]);
  });
});
