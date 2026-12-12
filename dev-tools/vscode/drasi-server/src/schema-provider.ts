import * as vscode from 'vscode';
import axios from 'axios';
import { ConnectionRegistry } from './sdk/config';
import { DrasiYamlDiagnosticProvider } from './yaml-diagnostic';
import { isDrasiYaml } from './drasi-yaml';
import { buildDrasiSchema } from './drasi-schema';

const SCHEMA_FILE_PREFIX = 'drasi-resources.schema';
const SCHEMA_FILE_NAME = `${SCHEMA_FILE_PREFIX}.json`;
const SCHEMA_FILE_STATE_KEY = 'drasiServer.schemaFileName';

export class SchemaProvider {
  private registry: ConnectionRegistry;
  private diagnosticProvider?: DrasiYamlDiagnosticProvider;
  private yamlApi?: any;
  private readonly schemaProviderUri = 'drasi-schema';
  private lastSchema?: any;
  private storageUri?: vscode.Uri;
  private globalState?: vscode.Memento;
  private schemaFileName?: string;

  constructor(registry: ConnectionRegistry, diagnosticProvider?: DrasiYamlDiagnosticProvider) {
    this.registry = registry;
    this.diagnosticProvider = diagnosticProvider;
  }

  async activate(context: vscode.ExtensionContext) {
    this.storageUri = context.globalStorageUri;
    this.globalState = context.globalState;
    await this.ensureStorage(context.globalStorageUri);
    await this.loadCachedSchema(context.globalStorageUri);
    await this.registerYamlApi();
    await this.refreshSchemas(context.globalStorageUri);
  }

  /**
   * Builds the schema from the connected Server: its configuration file
   * format (OpenAPI `DrasiServerConfig`) and the selected instance's
   * definition schema, which has the `config` schema of every kind the
   * Server has registered.
   */
  async refreshSchemas(storageUri: vscode.Uri, apiVersion?: string) {
    const connection = this.registry.getCurrentConnection();
    const version = apiVersion ?? 'v1';
    const previousSchemaFileName = this.getCachedSchemaFileName();
    const schemaFileName = this.buildSchemaFileName();
    const schemaUri = vscode.Uri.joinPath(storageUri, schemaFileName);
    try {
      if (!connection.instanceId) {
        throw new Error('Select an instance: its definition schema has the kinds its Server registered.');
      }
      const [openapi, definitionSchema] = await Promise.all([
        this.fetchJson(`${connection.url}/api/${version}/openapi.json`),
        this.fetchJson(`${connection.url}/api/${version}/instances/${encodeURIComponent(connection.instanceId)}/definition/schema`),
      ]);
      const schema = buildDrasiSchema(openapi, definitionSchema);
      this.lastSchema = schema;
      await vscode.workspace.fs.writeFile(schemaUri, new TextEncoder().encode(JSON.stringify(schema, null, 2)));
      await this.updateSchemaFileName(schemaFileName);
      this.registerSchemaContributor(schemaUri);
      await this.configureYamlSchemas(schemaUri);
      this.diagnosticProvider?.updateSchema(schema);
      await this.deleteOldSchemaFile(storageUri, previousSchemaFileName, schemaFileName);
    } catch (error) {
      const message = String(error);
      console.warn(`Failed to refresh schemas: ${message}`);
    }
  }

  async getOrRefreshSchema() {
    if (!this.lastSchema && this.storageUri) {
      await this.refreshSchemas(this.storageUri);
    }
    return this.lastSchema;
  }

  private async fetchJson(url: string) {
    const res = await axios.get(url, {
      validateStatus: () => true,
      timeout: 10000,
    });
    if (res.status < 200 || res.status >= 300) {
      throw new Error(`Failed to fetch ${url}: ${res.status} ${res.statusText}`);
    }
    return res.data;
  }

  private async loadCachedSchema(storageUri: vscode.Uri) {
    const schemaFileName = this.getCachedSchemaFileName();
    const schemaUri = vscode.Uri.joinPath(storageUri, schemaFileName);
    try {
      const data = await vscode.workspace.fs.readFile(schemaUri);
      const schema = JSON.parse(new TextDecoder('utf-8').decode(data));
      this.lastSchema = schema;
      this.schemaFileName = schemaFileName;
      await this.configureYamlSchemas(schemaUri);
      this.diagnosticProvider?.updateSchema(schema);
    } catch (_error) {
      // ignore if no cached schema yet
    }
  }

  private async configureYamlSchemas(schemaUri: vscode.Uri) {
    // Schema association is now handled entirely by the contributor callback
    // which detects drasi files by content (apiVersion: drasi.io/v1)
    this.registerSchemaContributor(schemaUri);
  }

  private async ensureStorage(storageUri: vscode.Uri) {
    try {
      await vscode.workspace.fs.createDirectory(storageUri);
    } catch (_error) {
      // ignore
    }
  }

  private async registerYamlApi() {
    if (this.yamlApi) {
      return;
    }
    const extension = vscode.extensions.getExtension('redhat.vscode-yaml');
    if (!extension) {
      return;
    }
    const api = await extension.activate();
    if (api?.registerContributor) {
      this.yamlApi = api;
    }
  }

  private registerSchemaContributor(schemaUri: vscode.Uri) {
    if (!this.yamlApi?.registerContributor) {
      return;
    }
    const contentUri = `${this.schemaProviderUri}://schema?cache=${this.globalState?.get<string>(`${SCHEMA_FILE_STATE_KEY}.timestamp`) ?? Date.now()}`;
    this.yamlApi.registerContributor(
      this.schemaProviderUri,
      (resource: string) => {
        if (!resource) {
          return undefined;
        }
        try {
          const uri = vscode.Uri.parse(resource);
          const doc = vscode.workspace.textDocuments.find(d => d.uri.toString() === uri.toString());
          if (doc && isDrasiYaml(doc.getText())) {
            return contentUri;
          }
        } catch {
          // ignore
        }
        return undefined;
      },
      (uri: string) => {
        if (uri === contentUri && this.lastSchema) {
          return JSON.stringify(this.lastSchema);
        }
        return undefined;
      },
      'drasi'
    );
  }

  private buildSchemaFileName() {
    return `${SCHEMA_FILE_PREFIX}.${Date.now()}.json`;
  }

  private getCachedSchemaFileName() {
    return this.schemaFileName
      ?? this.globalState?.get<string>(SCHEMA_FILE_STATE_KEY)
      ?? SCHEMA_FILE_NAME;
  }

  private async updateSchemaFileName(schemaFileName: string) {
    this.schemaFileName = schemaFileName;
    await this.globalState?.update(SCHEMA_FILE_STATE_KEY, schemaFileName);
    await this.globalState?.update(`${SCHEMA_FILE_STATE_KEY}.timestamp`, Date.now());
  }

  private async deleteOldSchemaFile(storageUri: vscode.Uri, previousSchemaFileName: string, schemaFileName: string) {
    if (!previousSchemaFileName || previousSchemaFileName === schemaFileName) {
      return;
    }
    try {
      await vscode.workspace.fs.delete(
        vscode.Uri.joinPath(storageUri, previousSchemaFileName),
        { useTrash: false }
      );
    } catch (_error) {
      // ignore if prior schema file does not exist
    }
  }
}
