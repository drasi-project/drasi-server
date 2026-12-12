import * as vscode from 'vscode';
import * as yaml from 'yaml';
import { DrasiClient, DrasiRequestError } from './drasi-client';
import { isDrasiYaml, parseDrasiApiVersion } from './drasi-yaml';
import { DefinitionBlock, DefinitionEntry, findDefinitions, locate } from './definition-document';
import { summarizeChange } from './change-summary';
import { ServerLauncher, extractPort } from './server-launcher';

type Mode = 'merge' | 'replace';

export class CodeLensProvider implements vscode.CodeLensProvider {
  private drasiClient: DrasiClient;
  private serverLauncher: ServerLauncher;
  private diagnostics: vscode.DiagnosticCollection;

  constructor(_extensionUri: vscode.Uri, drasiClient: DrasiClient) {
    this.drasiClient = drasiClient;
    this.serverLauncher = new ServerLauncher();
    this.diagnostics = vscode.languages.createDiagnosticCollection('drasi-server');

    vscode.commands.getCommands(true).then((commands) => {
      if (!commands.includes('editor.resource.apply')) {
        vscode.commands.registerCommand('editor.resource.apply', this.applyEntry.bind(this));
      }
      if (!commands.includes('drasi.definition.preview')) {
        vscode.commands.registerCommand('drasi.definition.preview', this.previewDefinition.bind(this));
      }
      if (!commands.includes('drasi.definition.apply')) {
        vscode.commands.registerCommand('drasi.definition.apply', this.applyDefinition.bind(this));
      }
      if (!commands.includes('drasi.server.launch')) {
        vscode.commands.registerCommand('drasi.server.launch', this.launchServer.bind(this));
      }
    });
  }

  provideCodeLenses(document: vscode.TextDocument): vscode.CodeLens[] {
    const codeLenses: vscode.CodeLens[] = [];
    const text = document.getText();
    if (!isDrasiYaml(text)) {
      return codeLenses;
    }

    if (parseDrasiApiVersion(text) !== undefined) {
      const start = new vscode.Position(0, 0);
      codeLenses.push(new vscode.CodeLens(new vscode.Range(start, start), {
        command: 'drasi.server.launch',
        title: '$(play) Launch Server',
        arguments: [document.uri.fsPath, extractPort(text)],
      }));
    }

    findDefinitions(text).forEach((definition, blockIndex) => {
      const start = document.positionAt(definition.range.start);
      const range = new vscode.Range(start, start);
      const target = definition.instanceId ? ` to ${definition.instanceId}` : '';
      codeLenses.push(
        new vscode.CodeLens(range, {
          command: 'drasi.definition.preview',
          title: 'Preview change',
          arguments: [document.uri, blockIndex, 'merge'],
        }),
        new vscode.CodeLens(range, {
          command: 'drasi.definition.apply',
          title: `Apply${target} (merge)`,
          tooltip: 'Add and update these components; remove nothing',
          arguments: [document.uri, blockIndex, 'merge'],
        }),
        new vscode.CodeLens(range, {
          command: 'drasi.definition.apply',
          title: `Apply${target} (replace)`,
          tooltip: 'Make the instance exactly this definition: what it omits is removed',
          arguments: [document.uri, blockIndex, 'replace'],
        }),
      );
      definition.entries.forEach((entry, entryIndex) => {
        const position = document.positionAt(entry.range.start);
        codeLenses.push(new vscode.CodeLens(new vscode.Range(position, position), {
          command: 'editor.resource.apply',
          title: 'Apply',
          tooltip: `Create or replace ${entry.name} on the instance`,
          arguments: [document.uri, blockIndex, entryIndex],
        }));
      });
    });

    return codeLenses;
  }

  async launchServer(configPath: string, defaultPort?: number) {
    await this.serverLauncher.launch(configPath, defaultPort);
  }

  private async definitionAt(uri: vscode.Uri, blockIndex: number): Promise<{ document: vscode.TextDocument; definition: DefinitionBlock } | undefined> {
    const document = await vscode.workspace.openTextDocument(uri);
    const definition = findDefinitions(document.getText())[blockIndex];
    if (!definition) {
      vscode.window.showErrorMessage('The definition changed; try again.');
      return undefined;
    }
    return { document, definition };
  }

  private async instanceFor(definition: DefinitionBlock): Promise<string> {
    return definition.instanceId ?? this.drasiClient.getCurrentInstanceId();
  }

  /** Shows the Server's located problems on the definition, or clears them. */
  private report(document: vscode.TextDocument, definition: DefinitionBlock, error: unknown, base: (string | number)[] = []) {
    if (!(error instanceof DrasiRequestError) || error.issues.length === 0) {
      this.diagnostics.delete(document.uri);
      vscode.window.showErrorMessage(String(error instanceof Error ? error.message : error));
      return;
    }
    this.diagnostics.set(document.uri, error.issues.map((issue) => {
      const range = locate(definition, issue.location, base);
      const diagnostic = new vscode.Diagnostic(
        new vscode.Range(document.positionAt(range.start), document.positionAt(range.end)),
        `${issue.location}: ${issue.message}`,
        vscode.DiagnosticSeverity.Error,
      );
      diagnostic.code = issue.rule;
      return diagnostic;
    }));
    vscode.window.showErrorMessage(`The Server refused the definition: ${error.issues.length} problem(s), shown in the file.`);
  }

  async previewDefinition(uri: vscode.Uri, blockIndex: number, mode: Mode) {
    const found = await this.definitionAt(uri, blockIndex);
    if (!found) {
      return;
    }
    const { document, definition } = found;
    try {
      const instanceId = await this.instanceFor(definition);
      const change = await this.drasiClient.previewDefinition(instanceId, definition.text, mode);
      this.diagnostics.delete(document.uri);
      const lines = summarizeChange(change);
      const preview = await vscode.workspace.openTextDocument({
        language: 'markdown',
        content: [
          `# Applying this definition to ${instanceId} (${mode})`,
          '',
          `From revision ${change.fromRevision}:`,
          '',
          ...(lines.length > 0 ? lines.map((line) => `- ${line}`) : ['- No change']),
          '',
        ].join('\n'),
      });
      await vscode.window.showTextDocument(preview, { preview: true, viewColumn: vscode.ViewColumn.Beside });
    } catch (error) {
      this.report(document, definition, error);
    }
  }

  async applyDefinition(uri: vscode.Uri, blockIndex: number, mode: Mode) {
    const found = await this.definitionAt(uri, blockIndex);
    if (!found) {
      return;
    }
    const { document, definition } = found;
    try {
      const instanceId = await this.instanceFor(definition);
      const preview = await this.drasiClient.previewDefinition(instanceId, definition.text, mode);
      const lines = summarizeChange(preview);
      if (lines.length === 0) {
        this.diagnostics.delete(document.uri);
        vscode.window.showInformationMessage(`${instanceId} already has this definition.`);
        return;
      }
      const confirm = await vscode.window.showWarningMessage(
        `Apply this definition to ${instanceId} (${mode})?`,
        { modal: true, detail: lines.join('\n') },
        'Apply',
      );
      if (confirm !== 'Apply') {
        return;
      }
      const change = await this.drasiClient.applyDefinition(instanceId, definition.text, mode, preview.fromRevision);
      this.diagnostics.delete(document.uri);
      vscode.window.showInformationMessage(`Applied to ${instanceId}: revision ${change?.revision ?? '?'}.`);
      vscode.commands.executeCommand('drasi.refresh');
    } catch (error) {
      this.report(document, definition, error);
    }
  }

  async applyEntry(uri: vscode.Uri, blockIndex: number, entryIndex: number) {
    const found = await this.definitionAt(uri, blockIndex);
    const entry: DefinitionEntry | undefined = found?.definition.entries[entryIndex];
    if (!found || !entry) {
      return;
    }
    const { document, definition } = found;
    try {
      const instanceId = await this.instanceFor(definition);
      const confirm = await vscode.window.showWarningMessage(
        `Create or replace ${entry.name} in ${instanceId}?`,
        { modal: true, detail: yaml.stringify({ [entry.section]: { [entry.name]: entry.entry } }) },
        'Apply',
      );
      if (confirm !== 'Apply') {
        return;
      }
      const change = await vscode.window.withProgress({
        title: `Applying ${entry.name}`,
        location: vscode.ProgressLocation.Notification,
      }, () => this.drasiClient.applyEntry(instanceId, entry.collection, entry.name, entry.entry));
      this.diagnostics.delete(document.uri);
      vscode.window.showInformationMessage(`${entry.name} applied: revision ${change?.revision ?? '?'}.`);
      vscode.commands.executeCommand('drasi.refresh');
    } catch (error) {
      this.report(document, definition, error);
    }
  }
}
