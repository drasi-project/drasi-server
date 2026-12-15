import { describe, expect, it } from 'vitest';
import { createElement } from 'react';
import { renderToString } from 'react-dom/server';
import { NativeSseProvider, validateNativeSseGraph as validateGraph, type NativeOutput } from '@drasi/example-native-sse';
import { queryIds } from './records';

const outputs: NativeOutput[] = queryIds.map(id => ({ id, component: id, port: 'out' }));
const validateNativeSseGraph = ({ runtime, reaction }: ReturnType<typeof instance>) =>
  validateGraph(runtime, reaction, outputs, 'wall-ui');

// The instance's running state and the SSE reaction's entry, as the Server returns them.
function instance() {
  return {
    runtime: {
      success: true,
      data: {
        instanceId: 'move-a-wall', running: true,
        components: [
          { name: 'wall-ui', role: 'reaction', status: 'Running' },
          ...queryIds.map(id => ({ name: id, role: 'continuousModel', continuousQuery: true, status: 'Running' })),
        ] as Array<{ name: string; role: string; status?: string }>,
      },
    },
    reaction: {
      success: true,
      data: {
        name: 'wall-ui', kind: 'drasi.reaction/sse',
        inputs: [...queryIds] as unknown[], config: { host: '127.0.0.1', port: 8422, ssePath: '/events' },
      },
    },
  };
}

describe('native SSE graph validation', () => {
  it('renders the shared package without relying on the consuming app JSX runtime', () => {
    expect(renderToString(createElement(NativeSseProvider, {
      origin: 'http://localhost', instanceId: 'move-a-wall', outputs,
      reactionId: 'wall-ui', endpoint: 'http://localhost/events', children: 'native',
    }))).toBe('native');
  });
  it('accepts an SSE reaction that reads every output', () => {
    expect(() => validateNativeSseGraph(instance())).not.toThrow();
  });
  it('rejects malformed reads rather than fabricating a resource', () => {
    for (const value of [null, {}, { success: true, data: {} }, { success: false }]) {
      expect(() => validateNativeSseGraph({ ...instance(), runtime: value as never })).toThrow();
      expect(() => validateNativeSseGraph({ ...instance(), reaction: value as never })).toThrow();
    }
  });
  it('rejects missing, incompatible and stopped components', () => {
    for (const change of [
      (value: ReturnType<typeof instance>) => { value.runtime.data.components.shift(); },
      (value: ReturnType<typeof instance>) => { value.runtime.data.components.pop(); },
      (value: ReturnType<typeof instance>) => { value.reaction.data.kind = 'drasi.reaction/log'; },
      (value: ReturnType<typeof instance>) => { value.reaction.data.name = 'other'; },
      (value: ReturnType<typeof instance>) => { value.runtime.data.components[0].status = 'Error'; },
      (value: ReturnType<typeof instance>) => { value.runtime.data.components[1].status = 'Stopped'; },
      (value: ReturnType<typeof instance>) => { delete value.runtime.data.components[1].status; },
      (value: ReturnType<typeof instance>) => { value.runtime.data.running = false; },
    ]) {
      const value = instance();
      change(value);
      expect(() => validateNativeSseGraph(value)).toThrow();
    }
  });
  it('accepts a source or continuous model output and rejects a producer that is not an output role', () => {
    const value = instance();
    value.runtime.data.components[1].role = 'source';
    expect(() => validateNativeSseGraph(value)).not.toThrow();
    value.runtime.data.components[1].role = 'continuousModel';
    expect(() => validateNativeSseGraph(value)).not.toThrow();
    value.runtime.data.components[1].role = 'reaction';
    expect(() => validateNativeSseGraph(value)).toThrow();
  });
  it('requires the reaction to read every selected output', () => {
    for (const change of [
      (value: ReturnType<typeof instance>) => { value.reaction.data.inputs.pop(); },
      (value: ReturnType<typeof instance>) => { value.reaction.data.inputs[0] = `${queryIds[0]}.errors`; },
      (value: ReturnType<typeof instance>) => { value.reaction.data.inputs[0] = { from: queryIds[0], as: 'renamed' }; },
      (value: ReturnType<typeof instance>) => { value.reaction.data.inputs[0] = { from: queryIds[0], port: 'errors' }; },
    ]) {
      const value = instance();
      change(value);
      expect(() => validateNativeSseGraph(value)).toThrow();
    }
    const value = instance();
    value.reaction.data.inputs[0] = { from: queryIds[0], port: 'out' };
    value.reaction.data.inputs[1] = `${queryIds[1]}.out`;
    outputs[1] = { ...outputs[1], id: `${queryIds[1]}.out` };
    try {
      expect(() => validateNativeSseGraph(value)).not.toThrow();
    } finally {
      outputs[1] = { id: queryIds[1], component: queryIds[1], port: 'out' };
    }
  });
});
