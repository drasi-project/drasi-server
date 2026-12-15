// Copyright 2026 The Drasi Authors.
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at http://www.apache.org/licenses/LICENSE-2.0

import { describe, expect, it, vi } from 'vitest';
import { DrasiClient } from '../src/client/DrasiClient';
import { DrasiError } from '../src/client/errors';
import { readComponent, readEntry, readQueryEntry, readResponse, readRows, readsFrom } from '../src/client/resources';
import captured from './fixtures/server-v1-definition/contract.json';
import { failure, json } from './server';

const queryDetails = { instanceId: 'demo', resourceKind: 'query' as const, resourceId: 'readings' };
const reactionDetails = { instanceId: 'demo', resourceKind: 'reaction' as const, resourceId: 'sse-stream' };

describe('real server read contract', () => {
  it('consumes captured query and reaction entries, statuses and snapshot through the public client', async () => {
    const fetcher = vi.fn<typeof fetch>(async input => {
      const url = new URL(String(input));
      const path = url.pathname;
      const record = Object.values(captured).find(item => 'path' in item && item.path === path);
      if (!record || !('body' in record)) throw new Error(`Unexpected request: ${path}`);
      return new Response(JSON.stringify(record.body));
    });
    const client = new DrasiClient({
      serverUrl: 'https://fixture.invalid', instanceId: 'demo', outputIds: ['readings'],
      reaction: { id: 'sse-stream', endpoint: 'https://proxy.invalid/events' }, fetch: fetcher,
    });
    await expect(client.validateResources()).resolves.toBeUndefined();
    const query = await client.getQuery('readings');
    expect(query.entry).toEqual(captured.query.body.data);
    expect(query).toMatchObject({ name: 'readings', status: 'Running', id: captured.queryStatus.body.data.id });
    const reaction = await client.getReaction();
    expect(reaction.entry).toEqual(captured.reaction.body.data);
    expect(reaction.status).toBe('Running');
    expect(await client.getQueryResults('readings')).toEqual(captured.snapshot.body.map(change => change.after));
    const entry = await client.getQueryEntry('readings');
    expect(entry.inputs).toEqual(['sensors']);
    expect(entry.config.query).toMatch(/^MATCH/);
    expect(fetcher.mock.calls.every(([, init]) => init?.method === 'GET')).toBe(true);
    await client.disconnect();
  });

  it('keeps entry fields the client does not interpret', () => {
    const value = {
      name: 'readings', kind: 'drasi.continuous-model/query', version: '1', description: 'All readings',
      inputs: ['sensors', { from: 'rooms.out', as: 'rooms', config: { nodes: ['Room'] } }],
      config: { query: 'MATCH (n) RETURN n', outboxCapacity: 10 }, stateStore: 'durable', autoStart: false,
    };
    expect(readQueryEntry(value, queryDetails)).toEqual(value);
  });

  it('reads a component requested by its UUID', () => {
    const value = { ...captured.query.body.data, id: 'query-uuid' };
    expect(readEntry(value, { ...queryDetails, resourceId: 'query-uuid' })).toEqual(value);
  });

  it.each([
    { name: 'other-query' }, { name: '' }, { kind: 7 }, { kind: '' }, { version: 1 }, { description: false },
    { config: null }, { config: [] }, { config: { query: 7 } }, { config: {} }, { inputs: 'sensors' },
    { inputs: [''] }, { inputs: [7] }, { inputs: [{ component: 'sensors' }] }, { inputs: [{ from: 'sensors', port: 7 }] },
    { inputs: [{ from: 'sensors', config: [] }] }, { autoStart: 'true' }, { stateStore: () => {} },
  ])('rejects a malformed query entry %j', change => {
    try {
      readQueryEntry({ ...captured.query.body.data, ...change }, queryDetails);
      throw new Error('Expected protocol rejection');
    } catch (error) {
      expect(error).toBeInstanceOf(DrasiError);
      expect(error).toMatchObject({ code: 'INVALID_PAYLOAD', retryable: false, ...queryDetails });
    }
  });

  it('accepts any reaction kind as a read; validation checks the SSE kind', () => {
    const value = { name: 'sse-stream', kind: 'drasi.reaction/log', inputs: ['readings'] };
    expect(readEntry(value, reactionDetails)).toEqual(value);
  });

  it.each([
    [{ name: 'other' }], [{ name: 'sse-stream', status: 'Mystery' }], [{ name: 'sse-stream', id: 7 }],
    [{ name: 'sse-stream', errorMessage: 7 }], [null],
  ])('rejects a malformed status %j', status => {
    const entry = readEntry(captured.reaction.body.data, reactionDetails);
    expect(() => readComponent(entry, status, reactionDetails)).toThrow(DrasiError);
  });

  it('reads a component the graph has not built yet without a status', () => {
    const entry = readEntry(captured.reaction.body.data, reactionDetails);
    expect(readComponent(entry, { name: 'sse-stream' }, reactionDetails)).toEqual({ name: 'sse-stream', entry });
  });

  it('matches a producer by name, by one of its ports, or by an input map', () => {
    const entry = { name: 'r', kind: 'k', inputs: ['a', 'b.out', { from: 'c' }, { from: 'd.late' }] };
    expect(['a', 'b', 'c', 'd'].every(name => readsFrom(entry, name))).toBe(true);
    expect(readsFrom(entry, 'b.out')).toBe(true);
    expect(readsFrom(entry, 'e')).toBe(false);
    expect(readsFrom({ name: 'r', kind: 'k' }, 'a')).toBe(false);
  });

  it.each([null, {}, [null], [42], [['nested-row']], [{ invalid: Infinity }], [{ nested: { value: undefined } }]])(
    'rejects snapshots that are not arrays of JSON objects: %j', value => {
      expect(() => readRows(value, queryDetails)).toThrow(DrasiError);
    },
  );

  it('accepts empty and nested JSON snapshots without asserting an application schema', () => {
    expect(readRows([], queryDetails)).toEqual([]);
    const rows = [{ list: [true, false, null, { value: 'unknown to client' }], number: 0 }];
    expect(readRows(rows, queryDetails)).toBe(rows);
  });

  it('rejects a nominally successful envelope containing an error', async () => {
    await expect(readResponse(new Response(JSON.stringify({ success: true, data: [], error: 'private' })), queryDetails))
      .rejects.toMatchObject({ code: 'INVALID_PAYLOAD' });
    await expect(readResponse(json(null), queryDetails)).resolves.toBeNull();
  });

  it.each(['CONTINUOUS_MODEL_NOT_FOUND', 'COMPONENT_NOT_FOUND'])(
    'reports the Server\'s %s for a missing query as it is', async code => {
      await expect(readResponse(failure(404, code), queryDetails))
        .rejects.toMatchObject({ code, resourceKind: 'query', resourceId: 'readings', status: 404 });
    },
  );
});
