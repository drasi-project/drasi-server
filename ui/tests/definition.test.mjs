import assert from "node:assert/strict";
import test from "node:test";
import { inputProducer, issueField, kindRequirements, lifecycleCollection, summarizeChange } from "../src/api/definition.ts";
import { admitReferences, fieldPath, literalSchema, locateIssues, locationRange } from "../src/utils/definitionSchema.ts";

test("an input names a component, or a port of one", () => {
  const names = new Set(["orders", "a.b"]);
  assert.deepEqual(inputProducer("orders", names), { producer: "orders", port: undefined });
  assert.deepEqual(inputProducer("orders.late", names), { producer: "orders", port: "late" });
  assert.deepEqual(inputProducer("a.b", names), { producer: "a.b", port: undefined });
  assert.deepEqual(inputProducer({ from: "orders", port: "out" }, names), { producer: "orders", port: "out" });
});

test("a problem is placed at its component's field", () => {
  const issues = [
    { location: "sources.orders.config.port", message: "must be an integer" },
    { location: "sources.orders.config.tables[1].name", message: "required" },
    { location: "sources.orders.inputs", message: "a source has no inputs" },
    { location: "sources.orders", message: "unknown kind" },
    { location: "reactions.other.kind", message: "not mine" },
  ];
  assert.equal(issueField(issues[0], "sources", "orders"), "config.port");
  assert.equal(issueField(issues[4], "sources", "orders"), undefined);
  assert.deepEqual(fieldPath("config.tables[1].name"), ["config", "tables", 1, "name"]);
  const located = locateIssues(issues, "sources", "orders");
  assert.deepEqual(located.config, {
    port: { __errors: ["must be an integer"] },
    tables: { 1: { name: { __errors: ["required"] } } },
  });
  assert.deepEqual(located.fields, { inputs: ["a source has no inputs"] });
  assert.deepEqual(located.other.map((issue) => issue.location), ["sources.orders", "reactions.other.kind"]);
});

test("a problem is located in a definition's text", () => {
  const text = "version: 1\ncontinuousModels:\n  late:\n    kind: drasi.continuous-model/query\n    inputs: [orders]\n";
  const [start, end] = locationRange(text, "continuousModels.late.inputs[0]");
  assert.equal(text.slice(start, end), "orders");
  const [kindStart] = locationRange(text, "continuousModels.late.kind.extra");
  assert.ok(text.slice(kindStart).startsWith("drasi.continuous-model/query"));
  assert.equal(locationRange(text, "sources.none"), undefined);
});

test("a reference is accepted for any plugin setting", () => {
  const schema = admitReferences({ type: "object", properties: { port: { type: "integer" }, hosts: { type: "array", items: { type: "string" } } } });
  assert.equal(schema.properties.port.anyOf[0].type, "integer");
  assert.match("${env:PORT}", new RegExp(schema.properties.port.anyOf[1].pattern));
  assert.equal(schema.properties.hosts.anyOf[0].items.anyOf[0].type, "string");
});

test("a change names its components and connections", () => {
  const lines = summarizeChange({
    revision: 4, fromRevision: 3, requestId: "r",
    operations: [
      { op: "deleted", before: { record: "component", id: "u9", name: "old", role: "reaction", kind: "drasi.reaction/log" } },
      { op: "deleted", before: { record: "connection", producer: "u1", outputPort: "out", subscriber: "u9", inputPort: "in" } },
      { op: "added", record: { record: "component", id: "u7", name: "late", role: "continuousModel", kind: "drasi.continuous-model/query" } },
      { op: "updated", before: { record: "component", id: "u1", name: "orders", role: "source", kind: "drasi.source/mock" }, after: { record: "component", id: "u1", name: "orders", role: "source", kind: "drasi.source/mock" } },
      { op: "deleted", before: { record: "resource", id: "source-progress/u9" } },
    ],
  });
  assert.deepEqual(lines, [
    "Removed reaction old (drasi.reaction/log)",
    "Disconnected orders.out → old.in",
    "Added continuous model late (drasi.continuous-model/query)",
    "Changed source orders (drasi.source/mock)",
    "Removed 1 derived resource",
  ]);
});

test("a form reads a setting's type and items from the value schema of a position that takes a reference", () => {
  const reference = { type: "string", pattern: "\\$\\{" };
  const served = {
    type: "object",
    properties: {
      port: { description: "Port", default: 8080, "x-ui:group": "Network", if: reference, then: { type: "string" }, else: { type: "integer", minimum: 0 } },
      origins: {
        description: "Origins",
        if: reference,
        then: { type: "string" },
        else: { type: "array", items: { if: reference, then: { type: "string" }, else: { type: "string", format: "uri" } } },
      },
      token: { type: "string", writeOnly: true, pattern: "^\\$\\{secret:" },
      routes: {
        if: reference,
        then: { type: "string" },
        else: { type: "object", additionalProperties: { if: reference, then: { type: "string" }, else: { type: "object", properties: { path: { if: reference, then: { type: "string" }, else: { type: "string" } } } } } },
      },
    },
  };
  const literal = literalSchema(served);
  assert.deepEqual(literal.properties.port, { type: "integer", minimum: 0, description: "Port", default: 8080, "x-ui:group": "Network" });
  assert.deepEqual(literal.properties.origins, { type: "array", items: { type: "string", format: "uri" }, description: "Origins" });
  assert.deepEqual(literal.properties.token, served.properties.token);
  assert.deepEqual(literal.properties.routes.additionalProperties.properties.path, { type: "string" });
});

test("a kind's requirements are summarized from its lists", () => {
  const claim = (capability, dimension, site, name) => ({ capability, dimension, site, ...(name ? { name } : {}) });
  assert.equal(
    kindRequirements({
      provides: [claim("startingState", "connection", "output", "out")],
      mayProvide: [claim("persistence", "binding", "component")],
      requires: [claim("secrets", "scope", "component")],
      mayRequire: [
        claim("persistence", "binding", "slot", "processing"),
        claim("stableComponentIds", "scope", "component"),
        claim("stableComponentIds", "scope", "component"),
      ],
    }),
    "requires: secrets · may require: persistence (slot processing), stableComponentIds",
  );
  assert.equal(kindRequirements({ provides: [], mayProvide: [], requires: [], mayRequire: [] }), "");
  assert.equal(kindRequirements(undefined), "");
});

test("every continuous model, not only a Continuous Query, starts and stops through its collection", () => {
  assert.equal(lifecycleCollection("continuousModels"), "continuous-models");
  assert.equal(lifecycleCollection("sources"), "sources");
  assert.equal(lifecycleCollection("reactions"), "reactions");
  assert.equal(lifecycleCollection("bootstrapProviders"), undefined);
  assert.equal(lifecycleCollection("services"), undefined);
});
