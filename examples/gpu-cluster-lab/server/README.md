# GPU Cluster Lab on Drasi Server

This directory runs the GPU Cluster Lab with the stock `drasi-server` as the
host of its graph. The Server loads the lab's graph definition as its `gpu-demo`
instance and loads every plugin the definition names, the lab's own telemetry
simulator included, as dynamic libraries.

The lab itself is in the sibling Drasi Core checkout, at
[drasi-core/examples/lib/gpu-cluster-lab](../../../../drasi-core/examples/lib/gpu-cluster-lab/README.md):
the definition, the simulator plugin, the control service, the database schema,
the UI, the launcher and the checks. Its
[operating and design guide](../../../../drasi-core/examples/lib/gpu-cluster-lab/embedded/README.md)
describes all of them, and everything it says applies here except which program
hosts the graph. Only that difference is in this directory:

| File | Purpose |
|---|---|
| [demo](demo) | The launcher. It runs the lab's own launcher with the settings below. |
| [server.yaml](server.yaml) | The Drasi Server configuration: one instance, defined by the lab's `gpu-demo.yaml`. |
| [compose.yaml](compose.yaml) | A Compose overlay that replaces the build and two environment settings of the lab's `drasi` service. |
| [server.Dockerfile](server.Dockerfile) | The image of that service: `drasi-server` and the plugin libraries. |

## Run

You need what the lab needs: Docker with Compose v2 and BuildKit, `git`,
`python3`, and the `drasi-server` and `drasi-core` checkouts side by side in one
directory. `./demo` stops with a message if it does not find the lab at
`../../../../drasi-core/examples/lib/gpu-cluster-lab`.

```sh
cd drasi-server/examples/gpu-cluster-lab/server
./demo up
```

When the launcher reports ready it prints the addresses: the lab at
`http://localhost:5400` and the Drasi Server UI at
`http://localhost:8080/ui/?instance=gpu-demo`.

`./demo` sets two variables and then runs
`drasi-core/examples/lib/gpu-cluster-lab/embedded/demo` with the arguments you
gave it:

| Variable | Value | Effect |
|---|---|---|
| `GPU_LAB_COMPOSE_OVERLAY` | this directory's `compose.yaml` | Applied after the lab's Compose file in every Compose call. |
| `GPU_LAB_PROJECT_SUFFIX` | `-server` | The Compose project is `gpu-cluster-lab-<checksum>-server`, so this version has its own containers, images and volumes. |

Every command of the lab's launcher therefore works here unchanged:

```sh
./demo status                       # containers and readiness
./demo logs drasi                   # the Server's log
./demo reset fragmentation          # load another starting scenario
./demo check --smoke                # a read-only check of the running lab
./demo down                         # stop; the database and the graph's store are kept
./demo destroy --confirm gpu-demo   # stop and delete both volumes
```

The guide lists [all commands](../../../../drasi-core/examples/lib/gpu-cluster-lab/embedded/README.md#launcher-commands)
and [all checks](../../../../drasi-core/examples/lib/gpu-cluster-lab/embedded/README.md#checks).
The isolated checks read the same two launcher variables, so they test the
images this version built.

The launcher's working files stay in the Drasi Core checkout: the credentials in
`embedded/.env` and the staged build sources in `embedded/.build`. Both versions
of the lab share them.

## What is built

`./demo up` and `./demo build` stage the current sources of both checkouts
(uncommitted changes included) and build the `drasi` service from
[server.Dockerfile](server.Dockerfile). Its build context is the lab directory in
the Drasi Core checkout, so the build reads the staged copy of the Dockerfile
there. The image holds three separate release builds, each with its own target
directory:

| Build | Command in the image build | Result |
|---|---|---|
| Drasi Server | `cargo build --locked --release --bin drasi-server` in `drasi-server`, after building the admin UI in `drasi-server/ui` | `/app/bin/drasi-server` |
| Drasi Core's plugins | `cargo build --locked --release --lib --features dynamic-plugin` for `drasi-source-postgres`, `drasi-bootstrap-provider-postgres`, `drasi-continuous-model-middleware`, `drasi-continuous-model-query`, `drasi-continuous-model-policy`, `drasi-continuous-model-optimizer`, `drasi-reaction-http` and `drasi-reaction-sse` | Eight libraries in `/app/plugins` |
| The lab's plugin | `cargo build --locked --release --lib --features dynamic-plugin` in the lab's `shared/crates/plugin` | `libgpu_lab.so`, copied to `/app/plugins/libdrasi_gpu_lab.so` |

The lab's library is renamed because the Server loads the files in its plugins
directory whose names begin with `libdrasi_`. The RocksDB store the definition
names needs no library: it is part of the Server.

The image places `server.yaml` and `gpu-demo.yaml` at the same relative paths
they have in the two checkouts, and starts the Server in this directory's
counterpart:

```sh
/app/bin/drasi-server --config server.yaml --plugins-dir /app/plugins
```

The control service's image, PostgreSQL and the checks are the lab's, unchanged.

## Configuration

[server.yaml](server.yaml) contains only Server settings; everything the graph
does is in the definition.

| Setting | Value | Meaning |
|---|---|---|
| `host` | `${SERVER_HOST:-127.0.0.1}` | The overlay sets `SERVER_HOST` to `0.0.0.0` so the control service can reach the API inside the Compose network. |
| `port` | `8080` | The management API and the admin UI. Published on the host's loopback as `DRASI_PORT` (8080). |
| `enableUi` | `true` | Serves the admin UI under `/ui`. |
| `persistConfig` | `false` | Changes made through the API are not written back to this file. |
| `verifyPlugins`, `autoInstallPlugins` | `false` | The plugins are built locally from the two checkouts, so signature verification and installation from a registry are off. |
| `instances[0].definitionFile` | `../../../../drasi-core/examples/lib/gpu-cluster-lab/shared/gpu-demo.yaml` | The lab's definition, relative to the Server's working directory. Run the Server from this directory. |
| `instances[0].predictableComponentIds` | `true` | A component's ID is the same on every start, so the source finds its replication slot and the relay finds its rows in the store again. |

The definition reads its own settings from the environment of the `drasi`
service: `PGHOST`, `REPLICATION_PASSWORD`, `PLAN_ENDPOINT` and `INTERNAL_TOKEN`
from the lab's Compose file, and `GPU_STATE_DIR` (`/var/lib/gpu-runtime`) from
the image. [compose.yaml](compose.yaml) changes two things of that service: the
Dockerfile, and the environment (`SERVER_HOST`, and `RUST_LOG` set to
`info,drasi_reaction_sse=warn`).

## How this differs from the lab's own host

| | Here | The lab's own host |
|---|---|---|
| Program | `drasi-server` | `gpu-runtime`, which embeds DrasiLib |
| Plugins | Dynamic libraries in `/app/plugins` | Linked statically |
| Definition | Read from `gpu-demo.yaml` at start | Compiled into the program |
| `GET /` on port 8080 | Redirects to `/ui/` | Redirects to `/ui/?instance=gpu-demo` |
| Compose project | `gpu-cluster-lab-<checksum>-server` | `gpu-cluster-lab-<checksum>` |

The graph, the database, the control service, the UI and the readiness rule are
identical.

## Known limitations

- **Both checkouts are required**, side by side. The definition, the lab's
  plugin and the launcher are in `drasi-core`; the UI build also uses
  `drasi-server/dev-tools/react` and `drasi-server/examples/native-sse-client`
  (package `@drasi/example-native-sse`).
- **Both versions use the same `.env`**, and so the same host ports, 5400 and
  8080. Stop one version before starting the other, or start one of them with
  different `DEMO_PORT` and `DRASI_PORT` values in the shell's environment,
  which Compose prefers to the values in `.env`.
- **A failed component shows no error text.** Drasi Server's runtime listing
  reports a failed component without its error message, so the lab's
  **System status** dialog shows "Failed" with no explanation. Read the cause in
  `./demo logs drasi`.
