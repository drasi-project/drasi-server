import * as vscode from 'vscode';
import { DrasiClient } from './drasi-client';
import { queryResultsView } from './webview/query-results-view';
import { processSseBuffer, sseData } from './query-sse';
import { applyChange, frameChanges, readSnapshot, type LiveRow, type LiveViewEndpoint } from './live-view';

/**
 * Shows a query's rows through the Server's live view: the Server's own SSE
 * reaction reads the query while the view is open, and the Server relays its
 * snapshot and event stream. The reaction is the Server's, never part of the
 * instance's definition. A view of another query opening or closing
 * recreates it: the stream ends, and the watcher reconnects and reloads the
 * snapshot.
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
      endpoint = this.drasiClient.liveViewEndpoint(await this.drasiClient.getCurrentInstanceId(), this.queryId);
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
        throw new Error(`the Server answered ${response.status} ${response.statusText} for ${endpoint.events}`);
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
        throw new Error(`the Server answered ${response.status} for the snapshot of ${endpoint.alias}`);
      }
      return readSnapshot(await response.json());
    }
    return undefined;
  }

  /** Reports a failure; only an unreachable Server (a network error) is retried. */
  private fail(error: unknown, controller: AbortController) {
    if (controller.signal.aborted || this.stopped) {return;}
    if (!(error instanceof TypeError)) {this.ended = true;}
    const message = error instanceof Error ? error.message : String(error);
    this.log.appendLine(message);
    this.post({ kind: 'error', message });
    controller.abort();
  }
}
