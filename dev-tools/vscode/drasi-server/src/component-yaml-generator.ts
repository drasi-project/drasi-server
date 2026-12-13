import * as vscode from 'vscode';
import * as yaml from 'yaml';
import axios from 'axios';
import { SchemaProvider } from './schema-provider';
import { componentKinds } from './drasi-schema';
import { ConnectionRegistry } from './sdk/config';
import { isGraphDefinition } from './drasi-yaml';

/** A definition section a generated entry is written in. */
type Section = 'sources' | 'continuousModels' | 'reactions';

const NOUNS: Record<Section, string> = {
  sources: 'source',
  continuousModels: 'continuous model',
  reactions: 'reaction',
};

interface CollectedSchema {
  properties: Record<string, any>;
  required: Set<string>;
}

export class ComponentYamlGenerator {
  private schemaProvider: SchemaProvider;
  private registry: ConnectionRegistry;

  constructor(schemaProvider: SchemaProvider, registry: ConnectionRegistry) {
    this.schemaProvider = schemaProvider;
    this.registry = registry;
  }

  async createSourceYaml() {
    await this.createComponentYaml('sources');
  }

  async createContinuousModelYaml() {
    await this.createComponentYaml('continuousModels');
  }

  async createReactionYaml() {
    await this.createComponentYaml('reactions');
  }

  /** The definition section of each kind the Server's plugins provide (`GET /plugins/kinds` groups them). */
  private async kindSections(): Promise<Map<string, string>> {
    const sections = new Map<string, string>();
    try {
      const { url } = this.registry.getCurrentConnection();
      const res = await axios.get(`${url}/api/v1/plugins/kinds`, { validateStatus: () => true, timeout: 10000 });
      if (res.status === 200 && res.data && typeof res.data === 'object') {
        for (const [section, kinds] of Object.entries(res.data as Record<string, unknown>)) {
          for (const entry of Array.isArray(kinds) ? kinds : []) {
            if (typeof entry?.kind === 'string') {
              sections.set(entry.kind, section);
            }
          }
        }
      }
    } catch {
      // Without sections every kind is offered.
    }
    return sections;
  }

  private async createComponentYaml(section: Section) {
    const schema = await this.schemaProvider.getOrRefreshSchema();
    const definitions = schema?.definitions ?? {};
    const kinds = componentKinds(schema);
    if (kinds.size === 0) {
      vscode.window.showErrorMessage('Drasi schemas are not available yet. Select an instance and try Refresh Schemas.');
      return;
    }
    const sections = await this.kindSections();
    const options = Array.from(kinds.keys())
      .filter((kind) => !sections.has(kind) || sections.get(kind) === section)
      .sort()
      .map((kind) => ({ label: kind, description: sections.has(kind) ? undefined : 'section not reported by the Server' }));
    const picked = await vscode.window.showQuickPick(options, { placeHolder: `Select the ${NOUNS[section]} kind` });
    if (!picked) {
      return;
    }

    const name = await promptForText(`${NOUNS[section]} name`, true);
    if (!name) {
      return;
    }
    const kind = picked.label;
    const entry: Record<string, unknown> = { kind };
    if (section !== 'sources') {
      const inputs = await promptForText(`${name} inputs (comma-separated component names, \`name.port\` for a port)`, false);
      const list = (inputs ?? '').split(',').map((input) => input.trim()).filter(Boolean);
      if (list.length > 0) {
        entry.inputs = list;
      }
    }
    const config = await promptForSchemaFields(collectSchema(kinds.get(kind), definitions), definitions, name);
    if (!config) {
      return;
    }
    if (Object.keys(config).length > 0) {
      entry.config = config;
    }
    await insertEntry(section, name, entry);
  }
}

/** Writes the entry into the active graph definition, or a new one. */
async function insertEntry(section: Section, name: string, entry: Record<string, unknown>) {
  let editor = vscode.window.activeTextEditor;
  if (!editor || editor.document.languageId !== 'yaml') {
    const doc = await vscode.workspace.openTextDocument({ language: 'yaml', content: 'version: 1\n' });
    editor = await vscode.window.showTextDocument(doc);
  }
  const doc = editor.document;
  const docText = doc.getText();
  const docs = yaml.parseAllDocuments(docText.trim() ? docText : 'version: 1\n');
  const target = await resolveDefinition(docs);
  if (!target) {
    return;
  }
  const path = [...target.path, section, name];
  if (target.doc.hasIn(path)) {
    vscode.window.showErrorMessage(`\`${name}\` already exists in ${section}.`);
    return;
  }
  target.doc.setIn(path, target.doc.createNode(entry));
  const newText = docs.map((item) => item.toString().trimEnd()).join('\n---\n') + '\n';
  await editor.edit((edit) => {
    edit.replace(new vscode.Range(doc.positionAt(0), doc.positionAt(docText.length)), newText);
  });
}

/**
 * The graph definition to write in: a definition document, or an instance's
 * inline `definition` in a Server configuration document.
 */
async function resolveDefinition(docs: yaml.Document.Parsed[]): Promise<{ doc: yaml.Document.Parsed; path: (string | number)[] } | undefined> {
  const definition = docs.find((doc) => isGraphDefinition(doc.toJS()));
  if (definition) {
    return { doc: definition, path: [] };
  }
  const config = docs.find((doc) => Array.isArray(doc.toJS()?.instances));
  if (!config) {
    vscode.window.showErrorMessage('The active file is neither a graph definition nor a Server configuration with instances.');
    return undefined;
  }
  const instances: any[] = config.toJS().instances;
  const inline = instances
    .map((instance, index) => ({ instance, index }))
    .filter(({ instance }) => instance && typeof instance.definition === 'object');
  if (inline.length === 0) {
    vscode.window.showErrorMessage('No instance has an inline `definition`; open its `definitionFile` instead.');
    return undefined;
  }
  const choice = inline.length === 1 ? inline[0] : (await vscode.window.showQuickPick(
    inline.map(({ instance, index }) => ({
      label: String(instance.definition?.instance?.id ?? `instance ${index + 1}`),
      entry: { instance, index },
    })),
    { placeHolder: 'Select the instance' },
  ))?.entry;
  return choice ? { doc: config, path: ['instances', choice.index, 'definition'] } : undefined;
}

function collectSchema(schema: any, definitions: Record<string, any>): CollectedSchema {
  const collected: CollectedSchema = { properties: {}, required: new Set<string>() };
  const visit = (value: any) => {
    const resolved = resolveSchema(value, definitions);
    if (!resolved || typeof resolved !== 'object') {
      return;
    }
    if (Array.isArray(resolved.allOf)) {
      resolved.allOf.forEach((entry: any) => visit(entry));
    }
    collected.properties = { ...collected.properties, ...(resolved.properties ?? {}) };
    if (Array.isArray(resolved.required)) {
      resolved.required.forEach((field: string) => collected.required.add(field));
    }
  };
  visit(schema);
  return collected;
}

/** Prompts for each `config` field, required ones first; an optional field may be skipped. */
async function promptForSchemaFields(
  collected: CollectedSchema,
  definitions: Record<string, any>,
  name: string,
) {
  const entries = Object.entries(collected.properties).sort((a, b) =>
    Number(collected.required.has(b[0])) - Number(collected.required.has(a[0])));
  const result: Record<string, unknown> = {};
  for (const [field, schema] of entries) {
    const required = collected.required.has(field);
    const value = await promptForValue(`${name} config.${field}`, schema, definitions, required);
    if (value === undefined) {
      if (required) {
        return undefined;
      }
      continue;
    }
    result[field] = value;
  }
  return result;
}

async function promptForValue(
  promptLabel: string,
  schema: any,
  definitions: Record<string, any>,
  required: boolean,
): Promise<unknown | undefined> {
  const resolved = resolveSchema(schema, definitions);
  if (resolved?.enum) {
    const options: { label: string; value: unknown }[] = resolved.enum.map((value: unknown) => ({ label: String(value), value }));
    if (!required) {
      options.unshift({ label: 'Skip', value: undefined });
    }
    return (await vscode.window.showQuickPick(options, { placeHolder: promptLabel }))?.value;
  }
  if (resolved?.type === 'boolean') {
    const options: { label: string; value: boolean | undefined }[] = [
      { label: 'true', value: true },
      { label: 'false', value: false },
    ];
    if (!required) {
      options.unshift({ label: 'Skip', value: undefined });
    }
    return (await vscode.window.showQuickPick(options, { placeHolder: promptLabel }))?.value;
  }
  if (resolved?.type === 'array') {
    return await promptForArrayValue(promptLabel, resolved, definitions, required);
  }
  if (resolved?.type === 'object') {
    return await promptForObjectValue(promptLabel, required);
  }
  if (resolved?.type === 'integer' || resolved?.type === 'number') {
    return await promptForNumber(promptLabel, required, resolved?.default);
  }
  const value = await promptForText(promptLabel, required, resolved?.default);
  return value === undefined || value === '' ? undefined : parseScalar(value, resolved);
}

async function promptForArrayValue(
  promptLabel: string,
  schema: any,
  definitions: Record<string, any>,
  required: boolean
): Promise<unknown | undefined> {
  const items = resolveSchema(schema.items, definitions);
  if (items?.type === 'string' || items?.enum) {
    const input = await promptForText(`${promptLabel} (comma-separated)`, required);
    if (!input) {
      return undefined;
    }
    return input.split(',').map((entry) => entry.trim()).filter(Boolean);
  }

  const input = await promptForText(`${promptLabel} (JSON array)`, required);
  if (!input) {
    return undefined;
  }
  try {
    const parsed = JSON.parse(input);
    return Array.isArray(parsed) ? parsed : undefined;
  } catch (_error) {
    vscode.window.showErrorMessage(`Invalid JSON for ${promptLabel}.`);
    return undefined;
  }
}

async function promptForObjectValue(promptLabel: string, required: boolean): Promise<unknown | undefined> {
  const input = await promptForText(`${promptLabel} (JSON object)`, required);
  if (!input) {
    return undefined;
  }
  try {
    return JSON.parse(input);
  } catch (_error) {
    vscode.window.showErrorMessage(`Invalid JSON for ${promptLabel}.`);
    return undefined;
  }
}

async function promptForNumber(
  promptLabel: string,
  required: boolean,
  defaultValue?: number
): Promise<number | undefined> {
  const input = await promptForText(promptLabel, required, defaultValue);
  if (!input) {
    return undefined;
  }
  const parsed = Number(input);
  if (Number.isNaN(parsed)) {
    vscode.window.showErrorMessage(`${promptLabel} must be a number.`);
    return undefined;
  }
  return parsed;
}

function parseScalar(input: string, schema: any): unknown {
  const trimmed = input.trim();
  if (trimmed.startsWith('{') || trimmed.startsWith('[')) {
    try {
      return JSON.parse(trimmed);
    } catch (_error) {
      return input;
    }
  }
  if (schema?.type === 'integer' || schema?.type === 'number') {
    const parsed = Number(trimmed);
    return Number.isNaN(parsed) ? input : parsed;
  }
  if (schema?.type === 'boolean') {
    if (trimmed.toLowerCase() === 'true') {
      return true;
    }
    if (trimmed.toLowerCase() === 'false') {
      return false;
    }
  }
  return input;
}

async function promptForText(promptLabel: string, required: boolean, defaultValue?: unknown): Promise<string | undefined> {
  const value = await vscode.window.showInputBox({
    prompt: promptLabel,
    placeHolder: defaultValue !== undefined ? String(defaultValue) : undefined,
    ignoreFocusOut: true,
  });
  if (value === undefined) {
    return undefined;
  }
  if (!value && required && defaultValue === undefined) {
    vscode.window.showErrorMessage(`${promptLabel} is required.`);
    return undefined;
  }
  if (!value && defaultValue !== undefined) {
    return String(defaultValue);
  }
  return value;
}

function resolveSchema(schema: any, definitions: Record<string, any>): any {
  if (!schema || typeof schema !== 'object') {
    return schema;
  }
  if (schema.$ref && typeof schema.$ref === 'string') {
    const refName = schema.$ref.replace('#/definitions/', '');
    return resolveSchema(definitions[refName], definitions);
  }
  return schema;
}
