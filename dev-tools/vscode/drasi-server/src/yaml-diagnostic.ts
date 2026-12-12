import * as vscode from 'vscode';
import * as yaml from 'yaml';
import Ajv, { ErrorObject, ValidateFunction } from 'ajv';
import { isDrasiYaml } from './drasi-yaml';
import { REFERENCE } from './drasi-schema';

/**
 * Validates Drasi YAML files (Server configuration files and graph
 * definition files) against the schema of the connected Server.
 */
export class DrasiYamlDiagnosticProvider {
  private diagnosticCollection: vscode.DiagnosticCollection;
  private ajv: Ajv;
  private validator: ValidateFunction | undefined;

  constructor() {
    this.diagnosticCollection = vscode.languages.createDiagnosticCollection('drasi-yaml');
    this.ajv = new Ajv({ strict: false, allErrors: true });
  }

  activate(context: vscode.ExtensionContext) {
    context.subscriptions.push(this.diagnosticCollection);

    context.subscriptions.push(
      vscode.workspace.onDidOpenTextDocument((doc) => this.validateDocument(doc)),
      vscode.workspace.onDidChangeTextDocument((e) => this.validateDocument(e.document)),
      vscode.workspace.onDidCloseTextDocument((doc) => this.diagnosticCollection.delete(doc.uri))
    );

    vscode.workspace.textDocuments.forEach((doc) => this.validateDocument(doc));
  }

  updateSchema(schema: any) {
    this.validator = this.ajv.compile(schema);
    vscode.workspace.textDocuments.forEach((doc) => this.validateDocument(doc));
  }

  private validateDocument(document: vscode.TextDocument) {
    if (document.languageId !== 'yaml' || !this.validator || !isDrasiYaml(document.getText())) {
      return;
    }
    const diagnostics: vscode.Diagnostic[] = [];
    try {
      for (const doc of yaml.parseAllDocuments(document.getText())) {
        const value = doc.toJS();
        if (!value || typeof value !== 'object' || this.validator(value)) {
          continue;
        }
        for (const error of this.validator.errors ?? []) {
          // A failed branch is reported by its own errors, and a value that is
          // not a reference by the error of the field's own schema.
          if (error.keyword === 'if' || error.keyword === 'anyOf' ||
              (error.keyword === 'pattern' && (error.params as { pattern?: string }).pattern === REFERENCE.pattern)) {
            continue;
          }
          diagnostics.push(diagnostic(document, doc, error));
        }
      }
    } catch (_error) {
      // parse errors are the YAML extension's
    }
    this.diagnosticCollection.set(document.uri, diagnostics);
  }
}

function diagnostic(document: vscode.TextDocument, doc: yaml.Document, error: ErrorObject): vscode.Diagnostic {
  const path = error.instancePath.split('/').filter(Boolean)
    .map((segment) => segment.replace(/~1/g, '/').replace(/~0/g, '~'))
    .map((segment) => (/^\d+$/.test(segment) ? Number(segment) : segment));
  let range = new vscode.Range(0, 0, 0, 0);
  for (let length = path.length; length >= 0; length--) {
    const node = length === 0 ? doc.contents : doc.getIn(path.slice(0, length), true);
    if (yaml.isNode(node) && node.range) {
      range = new vscode.Range(document.positionAt(node.range[0]), document.positionAt(node.range[1]));
      break;
    }
  }
  let message = error.message ?? 'invalid';
  const params = error.params as Record<string, any>;
  if (params?.allowedValues) {
    message += ` (allowed: ${params.allowedValues.join(', ')})`;
  }
  if (params?.missingProperty) {
    message = `Missing required property: ${params.missingProperty}`;
  }
  if (params?.additionalProperty) {
    message = `Unknown property: ${params.additionalProperty}`;
  }
  const where = error.instancePath ? `${error.instancePath.slice(1).replace(/\//g, '.')}: ` : '';
  return new vscode.Diagnostic(range, `${where}${message}`, vscode.DiagnosticSeverity.Error);
}
