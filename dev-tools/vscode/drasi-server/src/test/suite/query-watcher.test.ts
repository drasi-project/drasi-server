import * as assert from 'assert';
import { processSseBuffer, sseData } from '../../query-sse';
import { SSE_REACTION_KIND, applyChange, frameChanges, liveViewEndpoint, readSnapshot, readsQuery } from '../../live-view';

suite('QueryWatcher SSE data', () => {
  test('joins data lines and ignores comments, ids and event names', () => {
    assert.strictEqual(sseData(': keep-alive\nevent: message\nid: 7\ndata: {"a":\ndata:1}'), '{"a":\n1}');
    assert.strictEqual(sseData(': keep-alive'), '');
  });

  test('frames of other inputs and heartbeats carry no changes for the view', () => {
    const frame = (alias: string) => JSON.stringify({ output: { alias, component: 'c', port: 'out' }, sequence: 1, publishedAt: 1, changes: [] });
    assert.deepStrictEqual(frameChanges(frame('orders'), 'orders'), []);
    assert.strictEqual(frameChanges(frame('other'), 'orders'), undefined);
    assert.strictEqual(frameChanges('{"type":"heartbeat","ts":1}', 'orders'), undefined);
    assert.throws(() => frameChanges('not-json', 'orders'));
  });
});

suite('QueryWatcher live view', () => {
  const defaults = (setting: string) => ({ host: '127.0.0.1', port: 8080, ssePath: '/events' } as Record<string, unknown>)[setting];

  test('reads a query through an SSE reaction that reads it', () => {
    const entry = { kind: SSE_REACTION_KIND, inputs: ['orders'], config: { host: '0.0.0.0', port: 9001, outputs: { mine: { component: 'orders' } } } };
    assert.ok(readsQuery(entry, 'orders'));
    assert.ok(!readsQuery({ ...entry, kind: 'drasi.standard/log' }, 'orders'));
    assert.deepStrictEqual(liveViewEndpoint(entry, 'orders', 'http://drasi.example:8080', defaults), {
      events: 'http://drasi.example:9001/events',
      snapshot: 'http://drasi.example:9001/snapshot/mine',
      alias: 'mine',
    });
    assert.match(String(liveViewEndpoint({ ...entry, config: { authToken: 'x' } }, 'orders', 'http://h', defaults)), /token/);
  });

  test('applies a snapshot and graph changes by canonical identity', () => {
    const identity = (id: string) => ({ namespace: 'q', id });
    const rows = readSnapshot([{ operation: 'ADD', identity: identity('a'), after: { n: 1 } }]);
    applyChange(rows, { operation: 'PATCH', identity: identity('a'), after: { m: 2 }, removedProperties: ['n'] });
    applyChange(rows, { operation: 'ADD', identity: identity('b'), after: { n: 3 } });
    applyChange(rows, { operation: 'DELETE', identity: identity('b') });
    assert.deepStrictEqual([...rows.values()], [{ m: 2 }]);
    assert.throws(() => readSnapshot([{ operation: 'DELETE', identity: identity('a') }]));
  });
});

suite('QueryWatcher SSE Buffer Processing', () => {
  test('splits events on double newline (LF)', () => {
    const buffer = 'data: {"first":1}\n\ndata: {"second":2}\n\n';
    const { events, remaining } = processSseBuffer(buffer);
    
    assert.strictEqual(events.length, 2);
    assert.strictEqual(events[0], 'data: {"first":1}');
    assert.strictEqual(events[1], 'data: {"second":2}');
    assert.strictEqual(remaining, '');
  });

  test('splits events on double newline (CRLF)', () => {
    const buffer = 'data: {"first":1}\r\n\r\ndata: {"second":2}\r\n\r\n';
    const { events, remaining } = processSseBuffer(buffer);
    
    assert.strictEqual(events.length, 2);
    assert.strictEqual(events[0], 'data: {"first":1}');
    assert.strictEqual(events[1], 'data: {"second":2}');
    assert.strictEqual(remaining, '');
  });

  test('keeps partial event in remaining buffer', () => {
    const buffer = 'data: {"complete":true}\n\ndata: {"partial":';
    const { events, remaining } = processSseBuffer(buffer);
    
    assert.strictEqual(events.length, 1);
    assert.strictEqual(events[0], 'data: {"complete":true}');
    assert.strictEqual(remaining, 'data: {"partial":');
  });

  test('handles heartbeat events', () => {
    const buffer = ': heartbeat\n\ndata: {"real":"data"}\n\n';
    const { events, remaining } = processSseBuffer(buffer);
    
    assert.strictEqual(events.length, 2);
    assert.strictEqual(events[0], ': heartbeat');
    assert.strictEqual(events[1], 'data: {"real":"data"}');
    assert.strictEqual(remaining, '');
  });

  test('handles empty buffer', () => {
    const { events, remaining } = processSseBuffer('');
    
    assert.strictEqual(events.length, 0);
    assert.strictEqual(remaining, '');
  });

  test('handles buffer with no complete events', () => {
    const buffer = 'data: {"incomplete":true}';
    const { events, remaining } = processSseBuffer(buffer);
    
    assert.strictEqual(events.length, 0);
    assert.strictEqual(remaining, 'data: {"incomplete":true}');
  });
});
