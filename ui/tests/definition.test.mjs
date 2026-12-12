import assert from "node:assert/strict";
import test from "node:test";
import { inputProducer, issueField, summarizeChange } from "../src/api/definition.ts";
import { admitReferences, fieldPath, locateIssues, locationRange } from "../src/utils/definitionSchema.ts";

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
  const text = "version: 1\ntransformers:\n  late:\n    kind: drasi.query/indexed\n    inputs: [orders]\n";
  const [start, end] = locationRange(text, "transformers.late.inputs[0]");
  assert.equal(text.slice(start, end), "orders");
  const [kindStart] = locationRange(text, "transformers.late.kind.extra");
  assert.ok(text.slice(kindStart).startsWith("drasi.query/indexed"));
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
      { op: "deleted", before: { record: "component", id: "u9", name: "old", role: "Reaction", kind: "drasi.standard/log" } },
      { op: "deleted", before: { record: "connection", producer: "u1", outputPort: "out", consumer: "u9", inputPort: "in" } },
      { op: "updated", before: { record: "component", id: "u1", name: "orders", role: "Source", kind: "drasi.standard/mock" }, after: { record: "component", id: "u1", name: "orders", role: "Source", kind: "drasi.standard/mock" } },
      { op: "deleted", before: { record: "resource", id: "source-progress/u9" } },
    ],
  });
  assert.deepEqual(lines, [
    "Removed reaction old (drasi.standard/log)",
    "Disconnected orders.out → old.in",
    "Changed source orders (drasi.standard/mock)",
    "Removed 1 derived resource",
  ]);
});
