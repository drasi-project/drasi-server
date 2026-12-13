import assert from "node:assert/strict";
import test from "node:test";
import { instancePath, requireInstanceId } from "../src/api/paths.ts";

test("component operations require a selected instance", () => {
  for (const id of [undefined, ""]) {
    assert.throws(() => requireInstanceId(id), /Select an instance/);
    assert.throws(() => instancePath(id, "continuous-models"), /Select an instance/);
  }
});

test("scoped paths encode each identity exactly once", () => {
  assert.equal(instancePath("first", "continuous-models"), "/instances/first/continuous-models");
  assert.equal(
    instancePath("tenant/a %", "continuous-models", "q?/#", "status"),
    "/instances/tenant%2Fa%20%25/continuous-models/q%3F%2F%23/status",
  );
  assert.equal(instancePath("tenant%2Fa"), "/instances/tenant%252Fa");
});

test("empty identifiers and dot segments cannot escape their instance scope", () => {
  for (const id of ["", ".", ".."]) {
    assert.throws(() => instancePath("selected", "continuous-models", id), /Invalid/);
  }
  for (const id of [".", ".."]) {
    assert.throws(() => instancePath(id, "continuous-models"), /Invalid/);
  }
});
