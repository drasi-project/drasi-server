import * as vscode from 'vscode';
import { DrasiClient } from './drasi-client';
import { queryResultsView } from './webview/query-results-view';
import { processSseBuffer, sseData } from './query-sse';
import {
  SSE_REACTION_KIND, applyChange, frameChanges, liveViewEndpoint, readSnapshot, readsQuery,
  type LiveRow, type LiveViewEndpoint,
} from './live-view';

/**
 * Shows a query's rows as an SSE reaction that reads it streams them: the
 * reaction's snapshot, then its event stream. The Server serves no query
 * results itself, so a query without such a reaction is offered one, added
 * to the instance's definition like any other reaction.
 */
export class QueryWatcher {
  private log: vscode.OutputChannel;
  private resultsPanel: vscode.WebviewPanel | undefined;
  private extensionUri: vscode.Uri;
  private drasiClient: DrasiClient;
  private queryId: string;
  private stopped = false;
  private ended = false;
  private abortController: AbortController | undefined;

  constructor(queryId: string, extensionUri: vscode.Uri, drasiClient: DrasiClient) {
    this.log = vscode.window.createOutputChannel(`Query Watch: ${queryId}`, { log: true });
    this.extensionUri = extensionUri;
    this.queryId = queryId;
    this.drasiClient = drasiClient;
  }

  async start() {
    let endpoint: LiveViewEndpoint | undefined;
    try {
      endpoint = await this.chooseEndpoint();
    } catch (error) {
      vscode.window.showErrorMessage(`Cannot watch ${this.queryId}: ${error instanceof Error ? error.message : String(error)}`);
    }
    if (!endpoint) {
      this.log.dispose();
      return;
    }
    this.log.show();
    this.createResultsPanel();
    while (!this.stopped && !this.ended) {
      await this.follow(endpoint);
      if (this.stopped || this.ended) {return;}
      this.post({ kind: 'status', status: 'Reconnecting' });
      await new Promise((resolve) => setTimeout(resolve, 1000));
    }
  }

  /** The SSE reaction to read: the only one that reads the query, the one picked, or a new one. */
  private async chooseEndpoint(): Promise<LiveViewEndpoint | undefined> {
    const reactions = (await this.drasiClient.listReactions()).filter((reaction) => readsQuery(reaction.entry, this.queryId));
    let name: string | undefined;
    let entry: Record<string, unknown> | undefined;
    if (reactions.length === 0) {
      const added = await this.addReaction();
      if (!added) {return undefined;}
      [name, entry] = added;
    } else if (reactions.length === 1) {
      [name, entry] = [reactions[0].id, reactions[0].entry];
    } else {
      const picked = await vscode.window.showQuickPick(reactions.map((reaction) => reaction.id), {
        placeHolder: `Select the SSE reaction to watch ${this.queryId} through`,
      });
      const reaction = reactions.find((candidate) => candidate.id === picked);
      if (!reaction) {return undefined;}
      [name, entry] = [reaction.id, reaction.entry];
    }
    const defaults = await this.drasiClient.getKindDefaults(SSE_REACTION_KIND);
    const endpoint = liveViewEndpoint(entry, this.queryId, this.drasiClient.serverUrl, (setting) => defaults[setting]);
    if (typeof endpoint === 'string') {
      throw new Error(`the reaction ${name} cannot be read here: ${endpoint}`);
    }
    return endpoint;
  }

  /** Proposes an SSE reaction that reads the query and adds it once the user accepts. */
  private async addReaction(): Promise<[string, Record<string, unknown>] | undefined> {
    const choice = await vscode.window.showInformationMessage(
      `${this.queryId} has no SSE reaction. Query results are read through a reaction: add one to the instance's definition?`,
      'Add SSE reaction',
    );
    if (choice !== 'Add SSE reaction') {return undefined;}
    const name = await vscode.window.showInputBox({
      prompt: 'Name of the new SSE reaction',
      value: `${this.queryId}-live-view`,
      validateInput: (value) => (value.trim() ? undefined : 'A name is required'),
    });
    if (!name) {return undefined;}
    const port = await vscode.window.showInputBox({
      prompt: `Port the reaction listens on (on loopback, 127.0.0.1)`,
      validateInput: (value) => (/^\d+$/.test(value) && Number(value) > 0 && Number(value) < 65536 ? undefined : 'A port from 1 to 65535'),
    });
    if (!port) {return undefined;}
    const entry = {
      kind: SSE_REACTION_KIND,
      description: `Live view of ${this.queryId}`,
      inputs: [this.queryId],
      config: { host: '127.0.0.1', port: Number(port) },
    };
    const instanceId = await this.drasiClient.getCurrentInstanceId();
    await this.drasiClient.applyEntry(instanceId, 'reactions', name.trim(), entry);
    vscode.commands.executeCommand('drasi.refresh');
    return [name.trim(), entry];
  }

  private post(message: unknown) {
    this.resultsPanel?.webview.postMessage(message);
  }

  private createResultsPanel() {
    this.resultsPanel = vscode.window.createWebviewPanel(
      'queryWatch',
      `Query Watch: ${this.queryId}`,
      vscode.ViewColumn.One,
      {
        enableScripts: true,
        retainContextWhenHidden: true,
        localResourceRoots: [vscode.Uri.joinPath(this.extensionUri, 'out')],
      }
    );

    this.resultsPanel.webview.html = queryResultsView(this.resultsPanel.webview, this.extensionUri, 'Starting');

    this.resultsPanel.onDidDispose(() => {
      this.resultsPanel = undefined;
      this.stop();
    });
  }

  stop() {
    if (this.stopped) {return;}
    this.stopped = true;
    this.abortController?.abort();
    this.abortController = undefined;
    this.log.dispose();
  }

  /** Opens the event stream, loads the snapshot, then applies the frames that arrived meanwhile and after it. */
  private async follow(endpoint: LiveViewEndpoint): Promise<void> {
    const controller = new AbortController();
    this.abortController = controller;
    let reader: ReadableStreamDefaultReader<Uint8Array> | undefined;
    let rows: Map<string, LiveRow> | undefined;
    const pending: unknown[][] = [];
    const publish = () => this.post({ kind: 'results', results: [...(rows ?? new Map()).values()] });
    try {
      const response = await fetch(endpoint.events, {
        headers: { Accept: 'text/event-stream' },
        signal: controller.signal,
      });
      if (!response.ok || !response.body) {
        throw new Error(`the reaction answered ${response.status} ${response.statusText} for ${endpoint.events}`);
      }
      this.post({ kind: 'status', status: 'Loading snapshot' });
      reader = response.body.getReader();
      void this.loadSnapshot(endpoint, controller.signal).then((snapshot) => {
        if (!snapshot || controller.signal.aborted) {return;}
        for (const changes of pending) {changes.forEach((change) => applyChange(snapshot, change));}
        rows = snapshot;
        publish();
        this.post({ kind: 'status', status: `Streaming from ${endpoint.events}` });
      }).catch((error) => this.fail(error, controller));
      const decoder = new TextDecoder();
      let buffer = '';
      while (!this.stopped) {
        const { value, done } = await reader.read();
        if (done) {break;}
        buffer += decoder.decode(value, { stream: true });
        const parsed = processSseBuffer(buffer);
        buffer = parsed.remaining;
        for (const chunk of parsed.events) {
          const data = sseData(chunk);
          const changes = frameChanges(data, endpoint.alias);
          if (!changes) {continue;}
          this.post({ kind: 'raw', raw: data });
          if (rows) {
            changes.forEach((change) => applyChange(rows!, change));
            publish();
          } else {
            pending.push(changes);
          }
        }
      }
    } catch (error) {
      this.fail(error, controller);
    } finally {
      controller.abort();
      reader?.releaseLock();
      if (this.abortController === controller) {this.abortController = undefined;}
    }
  }

  private async loadSnapshot(endpoint: LiveViewEndpoint, signal: AbortSignal): Promise<Map<string, LiveRow> | undefined> {
    while (!signal.aborted) {
      const response = await fetch(endpoint.snapshot, { signal });
      if (response.status === 503 || response.status === 429) {
        await new Promise((resolve) => setTimeout(resolve, 1000));
        continue;
      }
      if (!response.ok) {
        throw new Error(`the reaction answered ${response.status} for its snapshot of ${endpoint.alias}`);
      }
      return readSnapshot(await response.json());
    }
    return undefined;
  }

  /** Reports a failure; only an unreachable reaction (a network error) is retried. */
  private fail(error: unknown, controller: AbortController) {
    if (controller.signal.aborted || this.stopped) {return;}
    if (!(error instanceof TypeError)) {this.ended = true;}
    const message = error instanceof Error ? error.message : String(error);
    this.log.appendLine(message);
    this.post({ kind: 'error', message });
    controller.abort();
  }
}
