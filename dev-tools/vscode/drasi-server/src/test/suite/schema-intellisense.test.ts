import * as assert from 'assert';
import * as fs from 'fs';
import * as path from 'path';
import * as vscode from 'vscode';
import { isDrasiYaml } from '../../drasi-yaml';

function delay(ms: number) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function workspaceRoot() {
  const root = process.env.TEST_WORKSPACE ?? vscode.workspace.workspaceFolders?.[0]?.uri.fsPath;
  if (!root) {
    assert.fail('No workspace root');
  }
  return root;
}

async function open(name: string, text: string) {
  const file = path.join(workspaceRoot(), name);
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, text);
  const doc = await vscode.workspace.openTextDocument(file);
  await vscode.window.showTextDocument(doc);
  await vscode.extensions.getExtension('DrasiProject.drasi-server')?.activate();
  await delay(1000);
  return doc;
}

suite('Drasi schema mapping', () => {
  test('a Server configuration file is a Drasi file', async () => {
    const doc = await open('marked.yaml', [
      'apiVersion: drasi.io/v1',
      'instances:',
      '  - definition:',
      '      version: 1',
      '      sources:',
      '        demo:',
      '          kind: drasi.source/mock',
      '',
    ].join('\n'));
    assert.ok(isDrasiYaml(doc.getText()));
  });

  test('a graph definition file is a Drasi file', async () => {
    const doc = await open('graphs/monitoring.yaml', 'version: 1\ncontinuousModels:\n  hot:\n    kind: drasi.continuous-model/query\n    inputs: [sensors]\n');
    assert.ok(isDrasiYaml(doc.getText()));
  });

  test('an environment-interpolated Server setting has no diagnostics', async () => {
    const doc = await open('marked.yaml', 'apiVersion: drasi.io/v1\nport: "${SERVER_PORT:-8080}"\n');
    const diagnostics = vscode.languages.getDiagnostics(doc.uri);
    assert.ok(diagnostics.length === 0, 'Expected no diagnostics for env-interpolated value');
  });

  test('a reference in a plugin setting has no diagnostics', async () => {
    const doc = await open('marked.yaml', [
      'apiVersion: drasi.io/v1',
      'instances:',
      '  - definition:',
      '      version: 1',
      '      sources:',
      '        demo:',
      '          kind: drasi.source/mock',
      '          config: {intervalMs: "${env:INTERVAL_MS}"}',
      '',
    ].join('\n'));
    const diagnostics = vscode.languages.getDiagnostics(doc.uri);
    assert.ok(
      diagnostics.every((diag) => !diag.message.includes('intervalMs')),
      `Expected no diagnostics for a reference, got: ${diagnostics.map((diag) => diag.message).join(', ')}`
    );
  });
});
