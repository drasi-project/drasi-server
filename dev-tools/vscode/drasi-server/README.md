# Drasi Server - Visual Studio Code Extension

The **Drasi Server** extension provides tools for managing and debugging Drasi Server resources directly inside Visual Studio Code. It offers features like a workspace explorer for YAML files, a live resource explorer, code actions for applying and debugging resources, and real-time query debugging.

## Features

- **Workspace Explorer**: Browse the components declared in the graph definitions of your YAML files
- **Drasi Explorer**: View and interact with the sources, continuous models (Continuous Queries included) and reactions running in drasi-server
- **Saved Servers**: Maintain a list of Drasi Server connections and switch between them
- **CodeLens Support**: Preview and apply a whole graph definition, apply one component, or launch the server, from inline actions
- **Launch Server**: Start a drasi-server instance from a config file with a single click
- **Watch**: A continuous model's live rows (a Continuous Query's results) in a webview, read through the Server's live view (`/api/v1/instances/{id}/live/{query}/events` and `/snapshot`): the Server's own SSE reaction reads the query while the view is open and the Server relays it. Nothing is added to the instance's definition.
- **Event & Log Streaming**: Stream events and logs from sources, continuous models and reactions in real time
- **Definitions and changes**: Export an instance's definition as YAML and read its journal of configuration changes
- **YAML Intellisense**: The schema of Server configuration files and graph definitions, with the `config` schema of every kind the connected Server registered, for autocompletion and validation
- **YAML Generators**: Scaffold a source, continuous model (a Continuous Query is one) or reaction entry from its kind's schema via guided prompts
- **Auto-Detection**: Server configuration files (`apiVersion: drasi.io/v1`) and graph definition files (`version: 1` with definition sections) are recognized automatically

## Requirements

- Drasi Server running (default: `http://localhost:8080`)
- Red Hat YAML extension (bundled — installed automatically)

## Configuration

Connection and binary settings are stored in **user** settings (not workspace), so personal server URLs are not written to `.vscode/settings.json`.

| Setting | Scope | Description |
|---------|-------|-------------|
| `drasiServer.connections` | User | Saved server connections |
| `drasiServer.currentConnectionId` | User | Active connection ID |
| `drasiServer.binaryPath` | User | Path to the `drasi-server` binary (used by the Launch Server command) |
| `drasiServer.url` | User | Seed URL for the first connection only — **legacy**, prefer `drasiServer.connections` (default: `http://localhost:8080`) |
| `drasiServer.instanceId` | User | Seed instance ID for the first connection only — **legacy**, prefer `drasiServer.connections` |

## Getting Started

### Add a Server

Use the **Drasi** view in the activity bar:

1. Right-click an existing server entry
2. Select **Add server**
3. Provide the server URL and a friendly name

To edit the active server URL, choose **Edit server URL**.

### Launch a Server

Open a Drasi config YAML file (one with `apiVersion: drasi.io/v1`). A **▶ Launch Server** code lens appears at the top. Click it to:

1. Select the `drasi-server` binary (first time only — saved to `drasiServer.binaryPath`)
2. Confirm or override the port number
3. The server launches in a VS Code terminal

You can also set the binary path ahead of time via the **Drasi Server: Configure Server Binary** command.

### Apply Definitions

Each graph definition in a Drasi YAML file — an instance's inline `definition`
in a Server configuration file, or a definition file of its own — shows three
code lenses:

- **Preview change** shows what applying it would add, change and remove.
- **Apply (merge)** adds and updates its components and removes nothing.
- **Apply (replace)** makes the instance exactly this definition: components
  it omits are removed.

An apply shows the previewed change and asks for confirmation, then applies at
the revision it previewed, so a concurrent change is refused rather than
overwritten. The target is the instance the definition names (`instance.id`),
else the selected instance.

Each component entry shows an **Apply** code lens that creates or replaces
that one component. When the Server refuses a definition or a component, each
problem it reports is shown in the file at the field it names.

Right-click an instance in the Drasi view (or use the command palette) to
**Export Instance Definition (YAML)** or **Show Configuration Changes**.

### Create Components

Right-click in a YAML editor and choose **Create Source YAML**, **Create
Continuous Model YAML**, or **Create Reaction YAML**. Pick a kind the connected
Server registered, give the component a name (and, for a continuous model or
reaction, its inputs), and answer the prompts for its `config`. The entry is
written into the active definition (or an instance's inline definition) under
the right section.

### Schemas

The schema comes from the connected Server: its OpenAPI document for the
configuration file and the selected instance's
`GET /api/v1/instances/{instanceId}/definition/schema` for definitions, which
includes the `config` schema of every registered kind. Select an instance in
the Drasi view, then run **Drasi Server: Refresh Schemas**. A reference
(`${env:...}`, `${secret:...}`, `${param:...}`) is accepted as the value of
any plugin setting.

## Development

```bash
cd dev-tools/vscode/drasi-server
npm install
npm run compile
```

Use the **Run Drasi Server Extension** launch configuration to start a development host.

### Testing

```bash
npm test
```

## License

Apache 2.0
