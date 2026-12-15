use super::*;
use anyhow::{Context, Result};
use drasi_host_sdk::{plugins::PluginLibrary, PluginRegistry};
use drasi_lib::test_support::results::{self, ResultsView};
use drasi_lib::DrasiLib;
use drasi_plugin_sdk::contracts::GraphChangeCodec;
use drasi_plugin_sdk::types::models::{Element, SourceChange};
use drasi_plugin_sdk::PluginComponent;
use drasi_plugin_sdk::PluginSource;
use model::{Entity, Shape};
use serde_json::{json, Value};
use source::{Command, Store};
use std::{sync::Arc, time::Duration};

/// A stable UUID standing in for a named component outside a graph.
pub(crate) fn test_id(name: &str) -> String {
    let hash = name.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("00000000-0000-0000-0000-{:012x}", hash & 0xffff_ffff_ffff)
}
pub(crate) fn native_start() -> drasi_plugin_sdk::lifecycle::StartContext {
    drasi_plugin_sdk::testing::contexts::start()
}
pub(crate) fn native_stop() -> drasi_plugin_sdk::lifecycle::StopContext {
    drasi_plugin_sdk::testing::contexts::stop(drasi_plugin_sdk::lifecycle::StopMode::Drain)
}

const COMMANDS: &str = "http://127.0.0.1:8423/commands";
const SNAPSHOTS: &str = "http://127.0.0.1:8422/snapshot";
const WAIT: Duration = Duration::from_secs(10);

/// The definition of server.yaml's only instance, as YAML text.
fn definition() -> Result<String> {
    let configuration: serde_yaml::Value = serde_yaml::from_str(include_str!("../server.yaml"))?;
    let instances = configuration["instances"]
        .as_sequence()
        .context("configured instances")?;
    anyhow::ensure!(instances.len() == 1, "server.yaml hosts one instance");
    Ok(serde_yaml::to_string(&instances[0]["definition"])?)
}

/// The plugins server.yaml names, linked statically: the scene, the query,
/// the Continuous Geometry and the SSE reaction.
fn plugins() -> Result<PluginRegistry> {
    let mut plugins = PluginRegistry::new();
    for definition in [
        plugin(),
        drasi_continuous_model_query::plugin(),
        drasi_continuous_model_geometry::plugin(),
        drasi_reaction_sse::plugin(),
    ] {
        plugins.register_plugin(PluginLibrary::from_definition(definition?)?)?;
    }
    Ok(plugins)
}

/// server.yaml's instance, running, with an application results view over
/// the queries the checks read.
struct Demo {
    core: DrasiLib,
    view: ResultsView,
    client: reqwest::Client,
    revision: u64,
}

impl Demo {
    async fn start() -> Result<Self> {
        let plugins = plugins()?;
        let core = DrasiLib::builder()
            .with_component_factories(plugins.factory_registry()?)
            .with_provider_registry(plugins.provider_registry()?.definition_registry()?)
            .with_management_resources(Arc::new(
                drasi_host_sdk::management::HostManagementResources::new(
                    &plugins,
                    Arc::new(drasi_core::middleware::MiddlewareTypeRegistry::new()),
                )?,
            ))
            .with_definition_yaml(definition()?)
            .build()
            .await?;
        core.start().await?;
        let view = results::add(
            &core,
            "checks",
            &[
                "journey-footprints",
                "obstacle-footprints",
                "obstructions",
                "affected-journeys",
                "scene-status",
            ],
        )
        .await?;
        let mut demo = Self {
            core,
            view,
            client: reqwest::Client::new(),
            revision: 0,
        };
        // The scene starts with the fixture as revision 1.
        demo.wait("scene-status", |rows| {
            rows.len() == 1 && rows[0]["revision"] == 1
        })
        .await?;
        demo.revision = 1;
        Ok(demo)
    }

    fn id(&self, name: &str) -> Result<String> {
        Ok(self
            .core
            .component_by_name(&drasi_lib::ComponentName::try_new(name)?)?
            .id()
            .to_string())
    }

    async fn wait(
        &self,
        query: &str,
        condition: impl FnMut(&[Value]) -> bool,
    ) -> Result<Vec<Value>> {
        self.view
            .wait_rows(&self.id(query)?, condition, WAIT)
            .await
            .with_context(|| format!("{query} did not reach the expected rows"))
    }

    fn rows(&self, query: &str) -> Result<Vec<Value>> {
        Ok(self.view.rows(&self.id(query)?))
    }

    /// Posts `command` as the UI does, at `expected`, and returns the
    /// response's status and body.
    async fn post(&self, expected: u64, command: Value) -> Result<(u16, Value)> {
        let response = self
            .client
            .post(COMMANDS)
            .header("x-wall-command", "1")
            .header("origin", "http://127.0.0.1:5421")
            .json(&json!({"expected_revision": expected, "command": command}))
            .send()
            .await?;
        Ok((response.status().as_u16(), response.json().await?))
    }

    /// Sends `command` at the current revision and waits until the scene
    /// status reports the revision it was accepted at.
    async fn send(&mut self, command: Value) -> Result<()> {
        let (status, body) = self.post(self.revision, command).await?;
        anyhow::ensure!(status == 200, "command refused: {status} {body}");
        let revision = body["accepted_revision"]
            .as_u64()
            .context("accepted revision")?;
        self.wait("scene-status", |rows| {
            rows.len() == 1 && rows[0]["revision"] == revision
        })
        .await?;
        self.revision = revision;
        Ok(())
    }

    async fn put(&mut self, entity: Entity) -> Result<()> {
        self.send(json!({"action": "put", "entity": entity})).await
    }

    async fn delete(&mut self, id: &str) -> Result<()> {
        self.send(json!({"action": "delete", "id": id})).await
    }

    async fn reset(&mut self) -> Result<()> {
        self.send(json!({"action": "reset"})).await?;
        self.wait("affected-journeys", <[Value]>::is_empty).await?;
        Ok(())
    }

    /// The rows the SSE reaction serves for `alias`, as the UI loads them.
    async fn snapshot(&self, alias: &str) -> Result<Vec<Value>> {
        let response = self
            .client
            .get(format!("{SNAPSHOTS}/{alias}"))
            .send()
            .await?
            .error_for_status()?;
        Ok(response.json().await?)
    }

    async fn stop(self) -> Result<()> {
        self.core.stop().await?;
        Ok(())
    }
}

fn wall(y: f64) -> Entity {
    let mut wall = model::fixture()["wall"].clone();
    wall.shape = Shape::Obstacle {
        vertices: vec![[10., y], [13., y], [13., y + 1.], [10., y + 1.]],
    };
    wall
}

fn nodes(output: &drasi_plugin_sdk::contracts::OutputEnvelope) -> Result<Vec<Element>> {
    Ok(GraphChangeCodec::decode_changes(&output.envelope)?
        .into_iter()
        .filter_map(|change| match change {
            SourceChange::Insert { element }
            | SourceChange::Replace { element }
            | SourceChange::Update { element, .. } => Some(element),
            _ => None,
        })
        .collect())
}

/// Applies `command` to `store` and returns the source's next output.
async fn emit(
    store: &mut Store,
    source: &mut source::SceneSource,
    command: Command,
) -> Result<drasi_plugin_sdk::contracts::OutputEnvelope> {
    store.command(store.revision, command).await?;
    source.next().await?.context("source output")
}

#[tokio::test]
async fn source_publishes_typed_plain_nodes_and_status() -> Result<()> {
    for entity in model::fixture().values() {
        let value = serde_json::to_value(entity)?;
        let mut keys: Vec<_> = value
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(keys, ["active", "id", "name", "shape"]);
        let mut obsolete = value;
        obsolete["floor"] = json!("ground");
        assert!(serde_json::from_value::<Entity>(obsolete).is_err());
    }
    let (mut store, mut source) = source::channel()?;
    source.start(&mut native_start()).await?;
    let output = emit(&mut store, &mut source, Command::Reset).await?;
    let nodes = nodes(&output)?;
    assert_eq!(nodes.len(), model::fixture().len() + 1);
    for node in &nodes {
        let metadata = node.metadata();
        let labels: Vec<_> = metadata.labels.iter().map(|l| l.to_string()).collect();
        let properties = Value::Object(node.properties().into());
        assert!(properties.get("payload").is_none());
        assert!(properties.get("floor").is_none());
        if labels == ["SceneStatus"] {
            assert_eq!(
                metadata.reference.element_id.as_ref(),
                "SceneStatus/current"
            );
            assert_eq!(properties["id"], "current");
            assert_eq!(properties["revision"], 1);
            assert_eq!(properties["command"], "reset");
            assert_eq!(properties["objects"], model::fixture().len());
            continue;
        }
        assert_eq!(labels.len(), 2, "{labels:?}");
        assert_eq!(labels[1], "SceneObject");
        let id = properties["id"].as_str().context("entity id")?;
        assert_eq!(
            metadata.reference.element_id.as_ref(),
            format!("{}/{id}", labels[0])
        );
        let entity = &model::fixture()[id];
        assert_eq!(labels[0], entity.label());
        assert_eq!(properties, entity.properties());
    }
    let journey = nodes
        .iter()
        .map(|node| Value::Object(node.properties().into()))
        .find(|properties| properties["id"] == "journey-ada")
        .context("journey node")?;
    assert_eq!(journey["kind"], "journey");
    assert_eq!(journey["cart_id"], "cart-ada");
    assert_eq!(journey["destination_id"], "packing");
    assert!(journey["points"].is_array());
    source.stop(&native_stop()).await?;
    Ok(())
}

#[tokio::test]
async fn reset_no_op_and_revision_conflicts() -> Result<()> {
    let (mut store, mut source) = source::channel()?;
    source.start(&mut native_start()).await?;
    emit(&mut store, &mut source, Command::Clear).await?;
    emit(&mut store, &mut source, Command::Reset).await?;
    emit(&mut store, &mut source, Command::Put { entity: wall(4.5) }).await?;
    let revision = store.revision;
    assert_eq!(
        store
            .command(revision, Command::Put { entity: wall(4.5) })
            .await?,
        revision
    );
    assert!(store
        .command(revision - 1, Command::Delete { id: "wall".into() })
        .await
        .is_err());
    assert!(
        tokio::time::timeout(Duration::from_millis(20), source.next())
            .await
            .is_err(),
        "no-op must not emit"
    );
    let output = emit(&mut store, &mut source, Command::Clear).await?;
    let status = nodes(&output)?
        .into_iter()
        .map(|node| Value::Object(node.properties().into()))
        .find(|properties| properties["id"] == "current")
        .context("status node")?;
    assert_eq!(status["objects"], 0);
    assert_eq!(status["command"], "clear");
    source.stop(&native_stop()).await?;
    Ok(())
}

/// server.yaml's graph, run with the real plugins it names: commands go to
/// the scene's HTTP listener as the UI sends them, and results are read
/// from reactions (an application results view and the SSE reaction's
/// snapshots). The listeners use server.yaml's fixed ports, so the
/// scenarios share one run.
#[tokio::test]
async fn server_yaml_graph_runs_the_demo_scenarios() -> Result<()> {
    let mut demo = Demo::start().await?;
    let outcome = async {
        footprints_and_wall_sweep(&mut demo).await?;
        obstacle_changes_enrich_and_retract(&mut demo).await?;
        path_changes_multiple_causes_and_metadata(&mut demo).await?;
        inactive_and_deleted_entities_retract(&mut demo).await?;
        commands_are_checked(&mut demo).await
    }
    .await;
    demo.stop().await?;
    outcome
}

async fn footprints_and_wall_sweep(demo: &mut Demo) -> Result<()> {
    demo.reset().await?;
    let journeys = demo
        .wait("journey-footprints", |rows| rows.len() == 2)
        .await?;
    let ada = journeys
        .iter()
        .find(|row| row["journey_id"] == "journey-ada")
        .context("ada footprint")?;
    assert_eq!(ada["cart_id"], "cart-ada");
    assert!(ada["radius"].is_number() && ada["clearance"].is_number());
    demo.wait("obstacle-footprints", |rows| rows.len() == 3)
        .await?;
    // The wall sweep the original local geometry was tested against.
    for (y, expected) in [
        (4.5, Some("journey-ada")),
        (5.5, Some("journey-ada")),
        (5.65, Some("journey-ada")),
        (5.65001, None),
        (9.0, Some("journey-grace")),
    ] {
        demo.put(wall(y)).await?;
        let found = demo
            .wait("obstructions", |rows| match expected {
                None => rows.is_empty(),
                Some(journey) => rows.len() == 1 && rows[0]["journey_id"] == journey,
            })
            .await?;
        if let Some(journey) = expected {
            let row = &found[0];
            assert_eq!(row["id"], format!("{journey}/wall"));
            assert_eq!(row["obstacle_id"], "wall");
            assert_eq!(
                row["cart_id"],
                if journey == "journey-ada" {
                    "cart-ada"
                } else {
                    "cart-grace"
                }
            );
            let distance = row["distance_m"].as_f64().context("distance")?;
            let required = row["required_m"].as_f64().context("required")?;
            assert!(distance <= required + 1e-7, "y={y}");
            if journey == "journey-ada" {
                assert!((required - 0.65).abs() < 1e-12, "{required}");
            }
        }
        demo.wait("affected-journeys", |rows| {
            rows.len() == usize::from(expected.is_some())
        })
        .await?;
    }
    Ok(())
}

async fn obstacle_changes_enrich_and_retract(demo: &mut Demo) -> Result<()> {
    demo.reset().await?;
    demo.put(wall(4.5)).await?;
    let rows = demo
        .wait("affected-journeys", |rows| rows.len() == 1)
        .await?;
    assert_eq!(rows[0]["id"], "journey-ada/wall");
    assert_eq!(rows[0]["cart"], "Ada");
    assert_eq!(rows[0]["task"], "Deliver packaging");
    assert_eq!(rows[0]["destination"], "Packing station");
    assert_eq!(rows[0]["obstacle"], "Movable wall");
    assert!((rows[0]["required_m"].as_f64().context("required")? - 0.65).abs() < 1e-12);
    // The UI loads the same rows from the SSE reaction.
    let snapshot = demo.snapshot("affected-journeys").await?;
    assert_eq!(snapshot.len(), 1, "{snapshot:?}");
    assert!(
        snapshot[0].to_string().contains("journey-ada/wall"),
        "{snapshot:?}"
    );
    let distance = rows[0]["distance_m"].clone();
    demo.put(wall(5.5)).await?;
    let rows = demo
        .wait("affected-journeys", |rows| {
            rows.len() == 1 && rows[0]["distance_m"] != distance
        })
        .await?;
    assert_eq!(rows[0]["id"], "journey-ada/wall");
    demo.delete("wall").await?;
    demo.wait("affected-journeys", <[Value]>::is_empty).await?;
    demo.wait("obstructions", <[Value]>::is_empty).await?;
    Ok(())
}

async fn path_changes_multiple_causes_and_metadata(demo: &mut Demo) -> Result<()> {
    demo.reset().await?;
    let mut path = model::fixture()["journey-ada"].clone();
    if let Shape::Journey { points, .. } = &mut path.shape {
        *points = vec![[2., 6.5], [21., 6.5]];
    }
    demo.put(path).await?;
    demo.wait("affected-journeys", |rows| rows.len() == 1)
        .await?;
    let mut second = wall(7.);
    second.id = "wall-two".into();
    second.name = "Second wall".into();
    demo.put(second).await?;
    demo.wait("affected-journeys", |rows| rows.len() == 2)
        .await?;
    demo.delete("wall").await?;
    demo.wait("affected-journeys", |rows| {
        rows.len() == 1 && rows[0]["obstacle"] == "Second wall"
    })
    .await?;
    let mut destination = model::fixture()["packing"].clone();
    destination.name = "Dispatch desk".into();
    demo.put(destination).await?;
    demo.wait("affected-journeys", |rows| {
        rows.len() == 1 && rows[0]["destination"] == "Dispatch desk"
    })
    .await?;
    let mut cart = model::fixture()["cart-ada"].clone();
    cart.name = "Ada II".into();
    demo.put(cart).await?;
    demo.wait("affected-journeys", |rows| {
        rows.len() == 1 && rows[0]["cart"] == "Ada II"
    })
    .await?;
    Ok(())
}

async fn inactive_and_deleted_entities_retract(demo: &mut Demo) -> Result<()> {
    for deleted in ["cart-ada", "journey-ada", "wall", "packing"] {
        demo.reset().await?;
        let mut inactive = wall(4.5);
        inactive.active = false;
        demo.put(inactive).await?;
        demo.wait("obstacle-footprints", |rows| {
            rows.len() == 2 && rows.iter().all(|row| row["obstacle_id"] != "wall")
        })
        .await?;
        assert!(demo.rows("affected-journeys")?.is_empty());
        demo.put(wall(4.5)).await?;
        demo.wait("affected-journeys", |rows| rows.len() == 1)
            .await?;
        demo.delete(deleted).await?;
        demo.wait("affected-journeys", <[Value]>::is_empty)
            .await
            .with_context(|| format!("deleting {deleted} must retract impact"))?;
    }
    demo.reset().await?;
    demo.put(wall(4.5)).await?;
    demo.wait("affected-journeys", |rows| rows.len() == 1)
        .await?;
    let mut cart = model::fixture()["cart-ada"].clone();
    cart.active = false;
    demo.put(cart).await?;
    demo.wait("obstructions", <[Value]>::is_empty).await?;
    demo.wait("affected-journeys", <[Value]>::is_empty).await?;
    Ok(())
}

async fn commands_are_checked(demo: &mut Demo) -> Result<()> {
    demo.reset().await?;
    let (status, body) = demo
        .post(demo.revision - 1, json!({"action": "clear"}))
        .await?;
    assert_eq!(status, 409, "{body}");
    let (status, _) = demo.post(demo.revision, json!({"action": "fly"})).await?;
    assert_eq!(status, 422);
    let refused = demo
        .client
        .post(COMMANDS)
        .json(&json!({"expected_revision": demo.revision, "command": {"action": "clear"}}))
        .send()
        .await?;
    assert_eq!(refused.status().as_u16(), 403);
    demo.send(json!({"action": "clear"})).await?;
    demo.wait("scene-status", |rows| {
        rows.len() == 1 && rows[0]["objects"] == 0 && rows[0]["command"] == "clear"
    })
    .await?;
    demo.wait("journey-footprints", <[Value]>::is_empty).await?;
    Ok(())
}
