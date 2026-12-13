import React, { useCallback, useEffect, useState, type ReactNode } from 'react';
import { DrasiClient, DrasiError, nativeGraphResultAdapter } from '@drasi/react/client';
import { DrasiClientProvider } from '@drasi/react/react';

function record(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function requireRunning(component: Record<string, unknown>, resourceId?: string): void {
  if (component.status === undefined || component.status === 'Starting' || component.status === 'Reconfiguring') {
    throw new DrasiError('RESOURCE_STARTING', { resourceId });
  }
  if (component.status === 'Stopped') throw new DrasiError('RESOURCE_STOPPED', { resourceId });
  if (component.status !== 'Running') throw new DrasiError('RESOURCE_UNAVAILABLE', { resourceId });
}

/**
 * One graph output the browser reads: its `id` (the input's label in the SSE
 * reaction, which is the producer's name unless the input sets `as`), and the
 * component and output port that produce its data. A source or a continuous
 * model (a Continuous Query among them) may be an output.
 */
export type NativeOutput = { readonly id: string; readonly component: string; readonly port: string };

const OUTPUT_ROLES = ['source', 'continuousModel', 'continuousQuery'];
const SSE_REACTION_KIND = 'drasi.network/sse-reaction';

function data(value: unknown): Record<string, unknown> {
  if (!record(value) || value.success !== true || !record(value.data)) throw new DrasiError('INVALID_PAYLOAD');
  return value.data;
}

/** Whether `input`, one of the reaction's `inputs`, reads `output`. */
function reads(input: unknown, output: NativeOutput): boolean {
  if (typeof input === 'string') {
    return input === output.id && (input === output.component || input === `${output.component}.${output.port}`);
  }
  if (!record(input) || typeof input.from !== 'string') return false;
  const label = typeof input.as === 'string' ? input.as : input.from;
  return label === output.id && (input.from === output.component || input.from === `${output.component}.${output.port}`) &&
    (input.port === undefined || input.port === output.port);
}

/**
 * Checks the instance's running state (`GET .../runtime`) and the SSE
 * reaction's entry (`GET .../reactions/{name}`): the reaction is an SSE
 * reaction that reads every output, and the reaction and each producer run.
 */
export function validateNativeSseGraph(
  runtime: unknown, reaction: unknown, outputs: readonly NativeOutput[], reactionId: string,
): void {
  const state = data(runtime);
  const entry = data(reaction);
  if (!Array.isArray(state.components) || entry.name !== reactionId) throw new DrasiError('INVALID_PAYLOAD');
  if (state.running !== true) throw new DrasiError('RESOURCE_UNAVAILABLE');
  const components: unknown[] = state.components;
  const named = (name: string) => components.find(component => record(component) && component.name === name);
  if (entry.kind !== SSE_REACTION_KIND || !Array.isArray(entry.inputs)) {
    throw new DrasiError('INCOMPATIBLE_RESOURCE', { resourceId: reactionId });
  }
  const inputs: unknown[] = entry.inputs;
  const reactionState = named(reactionId);
  requireRunning(record(reactionState) ? reactionState : {}, reactionId);
  for (const output of outputs) {
    const producer = named(output.component);
    if (!record(producer)) throw new DrasiError('OUTPUT_NOT_FOUND', { resourceId: output.id });
    if (typeof producer.role !== 'string' || !OUTPUT_ROLES.includes(producer.role)) {
      throw new DrasiError('INCOMPATIBLE_RESOURCE', { resourceId: output.id });
    }
    requireRunning(producer, output.id);
    if (!inputs.some(input => reads(input, output))) {
      throw new DrasiError('INCOMPATIBLE_RESOURCE', { resourceId: output.id });
    }
  }
}

// The SDK's default validator reads queries and their status one by one; this
// example validates any graph output (a source or a continuous model) from
// the instance's running state and the reaction's entry.
type NativeOptions = {
  origin: string; instanceId: string; outputs: readonly NativeOutput[]; reactionId: string; endpoint: string;
};

class NativeSseClient extends DrasiClient {
  constructor(private readonly nativeOptions: NativeOptions) {
    super({
      serverUrl: nativeOptions.origin, instanceId: nativeOptions.instanceId,
      outputIds: nativeOptions.outputs.map(output => output.id),
      reaction: { id: nativeOptions.reactionId, endpoint: nativeOptions.endpoint },
      resultAdapter: nativeGraphResultAdapter,
      // The reaction serves each output's snapshot as canonical ADD changes next to its event stream.
      graphSnapshots: { url: id => new URL(`/snapshot/${encodeURIComponent(id)}`, nativeOptions.endpoint).toString() },
    });
  }

  private async readInstance(path: string, signal: AbortSignal): Promise<unknown> {
    const { origin, instanceId } = this.nativeOptions;
    const response = await fetch(`${origin}/api/v1/instances/${encodeURIComponent(instanceId)}/${path}`, {
      signal, credentials: 'same-origin', redirect: 'error',
    });
    if (!response.ok) {
      const body: unknown = await response.json().catch(() => null);
      const code = record(body) ? body.code : null;
      throw new DrasiError(
        response.status === 401 ? 'UNAUTHENTICATED' :
        response.status === 403 ? 'FORBIDDEN' :
        code === 'REACTION_NOT_FOUND' ? 'REACTION_NOT_FOUND' :
        response.status === 404 ? 'INSTANCE_NOT_FOUND' : 'SERVER_UNAVAILABLE',
        { instanceId, status: response.status },
      );
    }
    return response.json();
  }

  override async validateResources(signal?: AbortSignal): Promise<void> {
    const deadline = AbortSignal.timeout(10_000);
    const requestSignal = signal ? AbortSignal.any([signal, deadline]) : deadline;
    try {
      const { outputs, reactionId } = this.nativeOptions;
      const [runtime, reaction] = await Promise.all([
        this.readInstance('runtime', requestSignal),
        this.readInstance(`reactions/${encodeURIComponent(reactionId)}`, requestSignal),
      ]);
      validateNativeSseGraph(runtime, reaction, outputs, reactionId);
    } catch (error) {
      signal?.throwIfAborted();
      if (error instanceof DrasiError) throw error;
      if (error instanceof SyntaxError) throw new DrasiError('INVALID_PAYLOAD');
      throw new DrasiError('SERVER_UNAVAILABLE', { instanceId: this.nativeOptions.instanceId });
    }
  }
}

export function NativeSseProvider({ children, origin, instanceId, outputs, reactionId, endpoint }: NativeOptions & { children: ReactNode }) {
  const [attempt, setAttempt] = useState(0);
  const [state, setState] = useState<{
    client: DrasiClient | null; initialized: boolean; error: DrasiError | null;
  }>({ client: null, initialized: false, error: null });
  const retry = useCallback(() => {
    setState(current => ({ ...current, initialized: false, error: null }));
    setAttempt(current => current + 1);
  }, []);
  useEffect(() => {
    const client = new NativeSseClient({ origin, instanceId, outputs, reactionId, endpoint });
    let active = true;
    setState({ client, initialized: false, error: null });
    const unsubscribe = client.onConnectionStatusChange(status => {
      if (active && status.error && !status.reconnecting) {
        setState({ client, initialized: false, error: status.error });
      }
    });
    void client.initialize().then(
      () => { if (active) setState({ client, initialized: true, error: null }); },
      error => {
        if (active) setState({
          client, initialized: false,
          error: error instanceof DrasiError ? error : new DrasiError('SERVER_UNAVAILABLE'),
        });
      },
    );
    return () => { active = false; unsubscribe(); void client.disconnect(); };
  }, [attempt, origin, instanceId, outputs, reactionId, endpoint]);
  return <DrasiClientProvider value={{ ...state, retry }}>{children}</DrasiClientProvider>;
}
