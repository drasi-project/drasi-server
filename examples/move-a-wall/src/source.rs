use crate::{
    model::{self, Entity, Scene},
    wire::{self, Emitter, Record, Records},
};
use anyhow::{ensure, Context, Result};
use async_trait::async_trait;
use axum::{
    extract::{DefaultBodyLimit, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use drasi_plugin_sdk::contracts::*;
use drasi_plugin_sdk::{
    lifecycle::{LifecycleResult, StartContext, StopContext},
    log,
    wire::Scope,
    PluginComponent, PluginSource,
};
use serde::Deserialize;
use serde_json::json;
use std::sync::{Arc, OnceLock};
use tokio::sync::mpsc;
use tokio::sync::{oneshot, Mutex};

/// Every scene entity is published with its kind label and this label.
pub const SCENE_OBJECT: &str = "SceneObject";
/// The single node describing the last accepted command.
pub const SCENE_STATUS: &str = "SceneStatus";

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    Put { entity: Entity },
    Delete { id: String },
    Reset,
    Clear,
}

pub struct Store {
    pub revision: u64,
    scene: Scene,
    emitter: Emitter,
    sender: mpsc::Sender<OutputEnvelope>,
}
pub struct SceneSource {
    descriptor: ComponentDescriptor,
    stream: StreamId,
    receiver: mpsc::Receiver<OutputEnvelope>,
    /// The output incarnation the host assigns at the first start, shared
    /// with the store that numbers the output.
    incarnation: Arc<OnceLock<u64>>,
    started: bool,
    http_store: Option<Arc<Mutex<Store>>>,
    server: Option<(
        oneshot::Sender<()>,
        tokio::task::JoinHandle<std::io::Result<()>>,
    )>,
}

/// The component ID of a source built by [`channel`] outside a graph.
pub const SCENE_TEST_ID: &str = "00000000-0000-0000-0000-00000000005c";

pub fn channel() -> Result<(Store, SceneSource)> {
    channel_with_descriptor(
        ComponentDescriptor::try_new(
            ComponentId::try_new(SCENE_TEST_ID)?,
            vec![wire::port("out", PortDirection::Output)?],
        )?,
        StreamId::try_new(format!("{SCENE_TEST_ID}/out"))?,
        None,
    )
}
fn channel_with_descriptor(
    descriptor: ComponentDescriptor,
    stream: StreamId,
    scope: Option<&Scope>,
) -> Result<(Store, SceneSource)> {
    let (sender, receiver) = mpsc::channel(32);
    let incarnation = Arc::new(OnceLock::new());
    Ok((
        Store {
            revision: 0,
            scene: Scene::new(),
            emitter: Emitter::new(
                stream.clone(),
                descriptor.id().clone(),
                scope,
                incarnation.clone(),
            ),
            sender,
        },
        SceneSource {
            descriptor,
            stream,
            receiver,
            incarnation,
            started: false,
            http_store: None,
            server: None,
        },
    ))
}
/// The scene source's settings: only the stream DrasiLib derives.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Configuration {
    stream: StreamId,
}

impl SceneSource {
    pub fn hosted(
        descriptor: ComponentDescriptor,
        configuration: serde_json::Value,
        scope: Option<&Scope>,
    ) -> Result<Self> {
        let Configuration { stream } = serde_json::from_value(configuration)?;
        let (store, mut source) = channel_with_descriptor(descriptor, stream, scope)?;
        source.http_store = Some(Arc::new(Mutex::new(store)));
        Ok(source)
    }
}
#[cfg(test)]
mod identity_tests {
    use super::*;

    #[tokio::test]
    async fn scene_progress_uses_constructed_component_not_stream_name() -> Result<()> {
        let scope = Scope {
            instance_id: "wall-instance".into(),
            graph_id: "wall-graph".into(),
            generation: 1,
        };
        let descriptor = ComponentDescriptor::try_new(
            ComponentId::try_new(crate::tests::test_id("scene-worker"))?,
            vec![wire::port("out", PortDirection::Output)?],
        )?;
        let stream = StreamId::try_new(format!("{}/out", crate::tests::test_id("scene-worker")))?;
        let (mut store, mut source) = channel_with_descriptor(descriptor, stream, Some(&scope))?;
        source.start(&mut crate::tests::native_start()).await?;
        store.command(0, Command::Reset).await?;
        let output = source.next().await?.context("scene output")?;
        let progress = GraphProducerProgress::from_envelope(&output.envelope)?
            .context("scene output progress")?;
        assert_eq!(
            progress.identity().component_id().as_str(),
            crate::tests::test_id("scene-worker")
        );
        assert_eq!(
            progress.identity().stream().as_str(),
            format!("{}/out", crate::tests::test_id("scene-worker"))
        );
        assert_eq!(progress.identity().construction_scope(), "wall-instance");
        assert_eq!(progress.identity().graph_id(), "wall-graph");
        assert!(!progress.identity().persistent());
        assert_eq!(progress.sequence(), 1);
        source.stop(&crate::tests::native_stop()).await?;
        Ok(())
    }
}
impl Store {
    pub async fn command(&mut self, expected: u64, command: Command) -> Result<u64> {
        ensure!(
            expected == self.revision,
            "revision conflict: expected {expected}, current {}; reconnect before retrying",
            self.revision
        );
        let mut next = self.scene.clone();
        let label = match command {
            Command::Put { entity } => {
                entity.validate()?;
                if let Some(old) = next.get(&entity.id) {
                    ensure!(
                        old.label() == entity.label(),
                        "an existing entity's kind cannot change"
                    );
                }
                next.insert(entity.id.clone(), entity);
                "put"
            }
            Command::Delete { id } => {
                ensure!(next.remove(&id).is_some(), "entity {id} does not exist");
                "delete"
            }
            Command::Reset => {
                next = model::fixture();
                "reset"
            }
            Command::Clear => {
                next.clear();
                "clear"
            }
        };
        model::validate_scene(&next)?;
        if next == self.scene && self.revision > 0 {
            return Ok(self.revision);
        }
        let revision = self
            .revision
            .checked_add(1)
            .context("input revision exhausted")?;
        let changed = self
            .scene
            .keys()
            .chain(next.keys())
            .filter(|id| self.scene.get(*id) != next.get(*id))
            .cloned()
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        let mut records = Records::new();
        for entity in next.values() {
            records.insert(
                format!("{}/{}", entity.label(), entity.id),
                Record {
                    labels: vec![entity.label(), SCENE_OBJECT],
                    properties: entity.properties(),
                },
            );
        }
        records.insert(
            format!("{SCENE_STATUS}/current"),
            Record {
                labels: vec![SCENE_STATUS],
                properties: json!({
                    "id": "current",
                    "revision": revision,
                    "command": label,
                    "changed": changed,
                    "objects": next.len(),
                }),
            },
        );
        // Reserve capacity before mutating the source's published state.
        let permit = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            self.sender.clone().reserve_owned(),
        )
        .await
        .context("source backpressure: command was not accepted")?
        .context("scene source is stopped")?;
        let mut output = self.emitter.replace(records)?;
        ensure!(
            output.len() == 1,
            "a command must produce one input envelope"
        );
        self.scene = next;
        self.revision = revision;
        permit.send(output.remove(0));
        Ok(revision)
    }
}

#[async_trait]
impl PluginComponent for SceneSource {
    fn descriptor(&self) -> &ComponentDescriptor {
        &self.descriptor
    }
    fn configuration(&self) -> Result<serde_json::Value> {
        Ok(json!({"stream": self.stream}))
    }
    drasi_plugin_sdk::passive_lifecycle!(initialize);
    async fn start(&mut self, ctx: &mut StartContext) -> LifecycleResult {
        async {
            ensure!(
                !self.started,
                "source restart requires a new graph and explicit bootstrap"
            );
            let incarnation = ctx.output_incarnation(&PortId::try_new("out")?)?;
            // The source keeps the incarnation of its first start.
            let _ = self.incarnation.set(incarnation);
            if let Some(store) = &self.http_store {
                let listener = tokio::net::TcpListener::bind("127.0.0.1:8423").await?;
                store.lock().await.command(0, Command::Reset).await?;
                let app = Router::new()
                    .route("/commands", post(command))
                    .route("/health", get(|| async { Json(json!({"source":"scene"})) }))
                    .layer(DefaultBodyLimit::max(64 * 1024))
                    .with_state(store.clone());
                let (stop, stopped) = oneshot::channel();
                let task = tokio::spawn(async move {
                    axum::serve(listener, app)
                        .with_graceful_shutdown(async {
                            let _ = stopped.await;
                        })
                        .await
                });
                self.server = Some((stop, task));
            }
            self.started = true;
            Ok::<_, anyhow::Error>(())
        }
        .await
        .map_err(Into::into)
    }
    // The host pulls `next`, so no output is produced while paused.
    drasi_plugin_sdk::passive_lifecycle!(pause, resume);
    async fn stop(&mut self, _ctx: &StopContext) -> LifecycleResult {
        async {
            self.receiver.close();
            if let Some((stop, task)) = self.server.take() {
                let _ = stop.send(());
                task.await??;
            }
            Ok::<_, anyhow::Error>(())
        }
        .await
        .map_err(Into::into)
    }
    drasi_plugin_sdk::passive_lifecycle!(dispose);
}
#[async_trait]
impl PluginSource for SceneSource {
    async fn next(&mut self) -> Result<Option<OutputEnvelope>> {
        if let Some((_, task)) = self.server.as_ref() {
            ensure!(
                !task.is_finished(),
                "scene command listener stopped unexpectedly"
            );
        }
        Ok(self.receiver.recv().await)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    expected_revision: u64,
    command: Command,
}
async fn command(
    State(store): State<Arc<Mutex<Store>>>,
    headers: HeaderMap,
    payload: std::result::Result<Json<Request>, axum::extract::rejection::JsonRejection>,
) -> Response {
    if headers.get("x-wall-command").and_then(|h| h.to_str().ok()) != Some("1")
        || headers
            .get("origin")
            .is_some_and(|h| h != "http://127.0.0.1:5421")
    {
        return (StatusCode::FORBIDDEN, Json(json!({"error":"commands require X-Wall-Command: 1 and origin http://127.0.0.1:5421"}))).into_response();
    }
    let request = match payload {
        Ok(Json(request)) => request,
        Err(error) => {
            log::warn!("Malformed command: {error}");
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(json!({"error":error.to_string()})),
            )
                .into_response();
        }
    };
    match store
        .lock()
        .await
        .command(request.expected_revision, request.command)
        .await
    {
        Ok(revision) => Json(json!({"accepted_revision":revision})).into_response(),
        Err(error) => {
            log::warn!("Command rejected: {error:#}");
            (
                StatusCode::CONFLICT,
                Json(json!({"error":format!("{error:#}")})),
            )
                .into_response()
        }
    }
}
