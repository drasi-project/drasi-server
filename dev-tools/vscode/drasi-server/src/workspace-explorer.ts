import * as vscode from 'vscode';
import { DrasiClient } from './drasi-client';
import { isDrasiYaml } from './drasi-yaml';
import { DefinitionEntry, findDefinitions } from './definition-document';

const ICONS: Record<string, string> = {
  sources: 'database',
  bootstrapProviders: 'cloud-download',
  continuousModels: 'code',
  reactions: 'zap',
  services: 'gear',
};

/** The Drasi YAML files of the workspace and the components their definitions declare. */
export class WorkspaceExplorer implements vscode.TreeDataProvider<ExplorerNode> {
  private _onDidChangeTreeData: vscode.EventEmitter<ExplorerNode | undefined | void> = new vscode.EventEmitter<ExplorerNode | undefined | void>();
  readonly onDidChangeTreeData: vscode.Event<ExplorerNode | undefined | void> = this._onDidChangeTreeData.event;
  private drasiClient: DrasiClient;

  constructor(_extensionUri: vscode.Uri, drasiClient: DrasiClient) {
    this.drasiClient = drasiClient;
    vscode.commands.registerCommand('workspace.refresh', this.refresh.bind(this));
    vscode.commands.registerCommand('workspace.resource.apply', this.applyResource.bind(this));
    vscode.commands.registerCommand('workspace.resource.goto', this.gotoResource.bind(this));
    vscode.workspace.onDidSaveTextDocument((evt) => {
      if (evt.languageId === 'yaml') {
        this.refresh();
      }
    });
  }

  refresh(): void {
    this._onDidChangeTreeData.fire();
  }

  getTreeItem(element: ExplorerNode): vscode.TreeItem | Thenable<vscode.TreeItem> {
    return element;
  }

  async getChildren(element?: ExplorerNode | undefined): Promise<ExplorerNode[]> {
    if (!vscode.workspace.workspaceFolders) {
      return [];
    }

    if (!element) {
      const result: ExplorerNode[] = [];
      const files = await vscode.workspace.findFiles('**/*.{yaml,yml}', '**/node_modules/**');
      for (const file of files.sort()) {
        try {
          const text = (await vscode.workspace.fs.readFile(file)).toString();
          if (isDrasiYaml(text) && findDefinitions(text).length > 0) {
            result.push(new FileNode(file));
          }
        } catch (_err) {
          // ignore unreadable files
        }
      }
      return result;
    }

    if (!(element instanceof FileNode) || !element.resourceUri) {
      return [];
    }
    const document = await vscode.workspace.openTextDocument(element.resourceUri);
    return findDefinitions(document.getText()).flatMap((definition) =>
      definition.entries.map((entry) => new ResourceNode(entry, definition.instanceId, element.resourceUri!, document.positionAt(entry.range.start).line)));
  }

  async gotoResource(node: ResourceNode) {
    if (!node?.fileUri) {
      return;
    }
    const doc = await vscode.workspace.openTextDocument(node.fileUri);
    const position = new vscode.Position(node.line, 0);
    await vscode.window.showTextDocument(doc, {
      selection: new vscode.Range(position, position),
    });
  }

  async applyResource(node: ResourceNode) {
    if (!node?.entry) {
      return;
    }
    const { name, collection, entry } = node.entry;
    try {
      const instanceId = node.instanceId ?? await this.drasiClient.getCurrentInstanceId();
      const confirm = await vscode.window.showWarningMessage(
        `Create or replace ${name} in ${instanceId}?`,
        'Yes',
        'No'
      );
      if (confirm !== 'Yes') {
        return;
      }
      await vscode.window.withProgress({
        title: `Applying ${name}`,
        location: vscode.ProgressLocation.Notification,
      }, () => this.drasiClient.applyEntry(instanceId, collection, name, entry));
      vscode.window.showInformationMessage(`${name} applied to ${instanceId}`);
    } catch (err) {
      vscode.window.showErrorMessage(`Error applying ${name}: ${err instanceof Error ? err.message : err}`);
    }
    vscode.commands.executeCommand('drasi.refresh');
  }
}

abstract class ExplorerNode extends vscode.TreeItem {
  resourceUri?: vscode.Uri;
}

class FileNode extends ExplorerNode {
  contextValue = 'fileNode';

  constructor(uri: vscode.Uri) {
    super(uri, vscode.TreeItemCollapsibleState.Expanded);
    this.resourceUri = uri;
  }
}

class ResourceNode extends ExplorerNode {
  contextValue = 'workspace.componentNode';
  entry: DefinitionEntry;
  instanceId?: string;
  fileUri: vscode.Uri;
  line: number;

  constructor(entry: DefinitionEntry, instanceId: string | undefined, fileUri: vscode.Uri, line: number) {
    super(entry.name, vscode.TreeItemCollapsibleState.None);
    this.entry = entry;
    this.instanceId = instanceId;
    this.fileUri = fileUri;
    this.line = line;
    this.description = `${entry.section} · ${String(entry.entry.kind ?? '')}`;
    this.iconPath = new vscode.ThemeIcon(ICONS[entry.section] ?? 'symbol-misc');
    this.command = {
      command: 'workspace.resource.goto',
      title: 'Go to component',
      arguments: [this],
    };
  }
}
