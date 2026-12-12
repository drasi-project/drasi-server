import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { architectureEdges as edges, architectureNodes as nodes, databaseInputs } from './architectureData';
import { queryIds } from './rows';

const source = (path: string) => readFileSync(fileURLToPath(new URL(path, import.meta.url)), 'utf8');
// The lab's graph definition: each component is a two-space-indented entry of
// its section.
const definition = source('../../gpu-demo.yaml');
const entry = (name: string) => {
  const start = definition.indexOf(`\n  ${name}:\n`);
  expect(start, name).toBeGreaterThan(-1);
  const rest = definition.slice(start + 1);
  const end = rest.slice(1).search(/\n {2}[\w-]+:\n|\n\S/);
  return end < 0 ? rest : rest.slice(0, end + 1);
};
const kind = (name: string) => entry(name).match(/\n {4}kind: (\S+)/)?.[1];
const reads = (name: string, producer: string) => {
  const text = entry(name);
  return text.includes(`\n    - from: ${producer}\n`) || text.includes(`\n    - ${producer}\n`)
    || new RegExp(`\\n {4}inputs: \\[[^\\]]*\\b${producer}\\b`).test(text);
};
const node = (id: string) => {
  const found = nodes.find(n => n.id === id);
  if (!found) throw new Error(`Missing architecture node ${id}`);
  return found;
};

describe('embedded architecture inventory and contracts', () => {
  it('has distinct identities, meaningful details and resolvable connection endpoints', () => {
    const ids = [...nodes, ...edges].map(item => item.id);
    expect(new Set(ids).size).toBe(ids.length);
    for (const component of nodes) {
      expect(component.title.trim().length).toBeGreaterThan(0);
      for (const value of [component.implementation, component.detail,
        component.input, component.output, component.example, component.note]) expect(value.trim().length).toBeGreaterThan(15);
      expect(component.x).toBeGreaterThan(0);
      expect(component.y).toBeGreaterThan(0);
      expect(component.x).toBeLessThan(1360);
      expect(component.y).toBeLessThan(850);
    }
    for (const edge of edges) {
      expect(edge.sources.length).toBeGreaterThan(0);
      expect(edge.targets.length).toBeGreaterThan(0);
      for (const id of [...edge.sources, ...edge.targets]) expect(nodes.some(n => n.id === id)).toBe(true);
      for (const value of [edge.title, edge.implementation, edge.detail, edge.schema, edge.changes, edge.note]) {
        expect(value.trim().length).toBeGreaterThan(15);
        expect(value).not.toMatch(/undefined|\[object Object\]/);
      }
      expect(edge.path).toMatch(/^M/);
    }
  });

  it('covers all nineteen real queries once and the nine UI subscriptions', () => {
    const inputs = source('../../crates/native/src/inputs.rs');
    const declared = nodes.flatMap(n => n.queryIds ?? []);
    const expected = ['input-configuration', ...queryIds, 'simulation-inputs', 'placement-pairs', 'placement-gpus',
      'placement-candidates', 'planner-policy', 'planner-solution', 'planner-status', 'plan-output', 'runtime-context'];
    expect(declared).toHaveLength(19);
    expect(new Set(declared).size).toBe(19);
    expect([...declared].sort()).toEqual(expected.sort());
    expect(node('views').queryIds).toEqual(queryIds);
    for (const id of expected) expect(kind(id), id).toBe('drasi.query/indexed');
    for (const [id, table] of databaseInputs) {
      expect(inputs).toContain(`"${id}"`);
      expect(entry('postgres')).toContain(`{table: ${table}, `);
    }
    expect(node('simulator').schema).toBe(source('../../queries/simulation-inputs.cypher'));
    expect(node('scheduling').schema).toBe(source('../../queries/placement-gpus.cypher'));
  });

  it('matches native and plugin implementations and meaningful connections without a hypothetical writer path', () => {
    for (const id of ['configuration', 'simulator', 'placement']) {
      const implementation = node(id).implementation.match(/gpu\.lab\/[\w-]+/)?.[0];
      expect(implementation).toBeDefined();
      expect(kind(id)).toBe(implementation);
    }
    expect(node('policy').implementation).toContain('drasi.standard/policy');
    expect(node('optimization').implementation).toContain('drasi.standard/optimization');
    expect(kind('policy')).toBe('drasi.standard/policy');
    expect(kind('solver')).toBe('drasi.standard/optimization');
    expect(kind('capacity-check')).toBe('drasi.standard/optimization');
    for (const [from, to] of [
      ['configuration', 'simulation-inputs'], ['configuration', 'placement-pairs'], ['placement-pairs', 'policy'],
      ['policy', 'planner-policy'], ['policy', 'solver'], ['simulator', 'placement-gpus'],
      ['placement-gpus', 'solver'], ['placement-gpus', 'capacity-check'], ['placement-candidates', 'solver'],
      ['solver', 'planner-solution'], ['solver', 'planner-status'], ['planner-solution', 'placement'],
      ['simulation-inputs', 'simulator'], ['planner-policy', 'simulator'],
      ['placement', 'plan-output'], ['plan-output', 'plan-writer'], ['placement', 'runtime-context'],
    ]) expect(reads(to, from), `${from} -> ${to}`).toBe(true);
    expect(edges.find(e => e.id === 'evidence')?.sources).toEqual(['simulator', 'placement', 'policy', 'optimization', 'status']);
    expect(edges.filter(e => e.sources.includes('optimization') && e.targets.includes('writer'))).toEqual([]);
    expect(edges.filter(e => e.targets.includes('writer')).map(e => e.id)).toEqual(['candidate']);
    expect(edges.find(e => e.id === 'write-outcomes')?.kind).toBe('lifecycle');
  });

  it('documents actual candidate and report fields, query payload and browser routes', () => {
    const contracts = source('../../crates/contracts/src/lib.rs');
    const candidate = contracts.split('pub struct Candidate {')[1].split('\n}')[0];
    const fields = [...candidate.matchAll(/pub (\w+):/g)].map(match => match[1]);
    const writer = edges.find(e => e.id === 'write-plan');
    for (const field of fields) expect(writer?.schema).toContain(`${field}:`);
    expect(contracts).toContain('pub const MEMORY_MIB: u32 = 81920;');
    expect(contracts).toContain('pub const PLANNING_UNITS: u32 = 85;');
    const samples = source('../../crates/simulator/src/lib.rs').split('pub struct Sample {')[1].split('\n}')[0];
    const report = edges.find(e => e.id === 'reports');
    for (const field of report?.schema.matchAll(/^\s+(\w+):/gm) ?? []) expect(samples).toContain(`pub ${field[1]}:`);
    expect(entry('plan-output')).toContain('MATCH (p:CandidatePlan) RETURN p.payload AS payload');
    const control = source('../../../embedded/control/main.rs');
    expect(control).toContain('.route("/internal/placement-plans", post(write_plan))');
    expect(control).toContain('.route("/events/gpu-demo", get(events))');
    expect(source('./main.tsx')).toContain('NativeSseProvider');
    expect(node('delivery').output).toContain('/events/gpu-demo');
    expect(node('postgres').note).toContain('WAL acknowledgement follows the atomic query commit');
  });
});
