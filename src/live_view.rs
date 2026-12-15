// Copyright 2026 The Drasi Authors.
// Licensed under the Apache License, Version 2.0.

//! Live views: the Server's own SSE reaction in each instance, which the
//! Web UI and the VS Code extension read through the Server's API port.
//!
//! Each instance gets one reaction, [`LIVE_VIEW_REACTION`], of the SSE
//! reaction kind, owned by the Server ([`LIVE_VIEW_OWNER`], specification
//! 4.7): it is kept out of the author's definition, never exported, and
//! changed only by the Server. The Server sets it up when the first view of
//! an instance opens; it reads the components that have an open view, and an
//! input is removed a little after its last view closes (the reaction itself
//! once no view is open). Its listener is on
//! the loopback address, and the Server relays its event stream and
//! snapshots (`/live/{name}/events`, `/live/{name}/snapshot`), so a browser
//! reaches it only through the Server, with the Server's access control and
//! TLS. The reaction requires a token, new at every start, that it reads
//! from the Server's own secret store ([`LIVE_VIEW_SECRETS`], also owned by
//! the Server and supplied by it); only the relay presents it. Until inputs can be rebound in place (CW-94), each change of its
//! inputs recreates it: every open view reconnects and reads the current
//! results again.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
    time::Duration,
};

use anyhow::{Context, Result};
use drasi_lib::definition::{ComponentEntry, GraphDefinition, InputEntry};
use drasi_lib::graph::{ComponentConstruction, ConfigurationValue};
use drasi_lib::management::HostChange;
use drasi_lib::DrasiLib;
use tokio::sync::Mutex;

/// The host that owns the live-view reaction.
pub const LIVE_VIEW_OWNER: &str = "drasi-server";

/// The name of the live-view reaction in every instance.
pub const LIVE_VIEW_REACTION: &str = "drasi-server.live-view";

/// The kind of the live-view reaction.
pub const SSE_REACTION_KIND: &str = "drasi.reaction/sse";

/// The Server's own secret store in every instance, `kind: drasi.secret-store/application`:
/// the Server supplies it, with the token of this run.
pub const LIVE_VIEW_SECRETS: &str = "drasi-server.live-view-secrets";

/// The secret of [`LIVE_VIEW_SECRETS`] that holds the token. DrasiLib
/// declares the reaction at each build with the reference's placeholder
/// (`${secret:live-view-token}`) in place of the token, so the name keeps
/// that placeholder within the SSE reaction's token rule (16 or more
/// characters).
pub const LIVE_VIEW_TOKEN: &str = "live-view-token";

/// A new random token for the live-view reactions of a run.
pub fn new_token() -> Arc<str> {
    format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
    .into()
}

/// `resources` with the Server's own secret store, which holds `token`.
pub fn with_live_view_secrets(
    resources: drasi_host_sdk::management::HostManagementResources,
    token: &str,
) -> Result<drasi_host_sdk::management::HostManagementResources> {
    use drasi_host_sdk::management::{ApplicationProvider, HostConfigurationResolver};
    resources.with_application_provider(
        LIVE_VIEW_SECRETS,
        ApplicationProvider::SecretStore(Arc::new(
            HostConfigurationResolver::new().with_secret(LIVE_VIEW_TOKEN, token),
        )),
    )
}

/// How long an input stays after its last view closes, so that a view that
/// reconnects (as every view does when the reaction is recreated) does not
/// recreate it again.
const RELEASE_AFTER: Duration = Duration::from_secs(5);

/// How long a view waits for the reaction to apply a change of its inputs.
const APPLY_TIMEOUT: Duration = Duration::from_secs(30);

/// The open views of every instance, and the live-view reaction each reads.
#[derive(Clone)]
pub struct LiveViews {
    instances: Arc<Mutex<BTreeMap<String, InstanceViews>>>,
    /// The token the reactions require in this run.
    token: Arc<str>,
}

#[derive(Default)]
struct InstanceViews {
    /// The reaction's loopback port, once it is set up.
    port: Option<u16>,
    /// The number of open views of each component.
    open: BTreeMap<String, usize>,
    /// The inputs the reaction has.
    applied: BTreeSet<String>,
}

/// An open view of one component. Dropping it closes the view.
pub struct LiveView {
    views: LiveViews,
    instance_id: String,
    core: Arc<DrasiLib>,
    component: String,
    port: u16,
}

impl LiveView {
    /// Where the reaction listens: `http://127.0.0.1:<port>`.
    pub fn origin(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    /// The token the reaction requires.
    pub fn token(&self) -> &str {
        &self.views.token
    }

    /// The component the view reads, which is also its alias in the
    /// reaction's frames and snapshots.
    pub fn component(&self) -> &str {
        &self.component
    }
}

impl Drop for LiveView {
    fn drop(&mut self) {
        let views = self.views.clone();
        let instance_id = std::mem::take(&mut self.instance_id);
        let component = std::mem::take(&mut self.component);
        let core = self.core.clone();
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move {
                views.close(&instance_id, &core, &component).await;
            });
        }
    }
}

impl LiveViews {
    /// The live views of a run whose reactions require `token`.
    pub fn new(token: Arc<str>) -> Self {
        Self {
            instances: Arc::default(),
            token,
        }
    }

    /// Opens a view of `component` in the instance `instance_id`: the
    /// reaction reads it once this returns.
    pub async fn open(
        &self,
        instance_id: &str,
        core: Arc<DrasiLib>,
        component: &str,
    ) -> Result<LiveView> {
        let mut instances = self.instances.lock().await;
        let state = instances.entry(instance_id.to_string()).or_default();
        if state.port.is_none() {
            let (port, applied) = match stored(&core)? {
                Some(stored) => stored,
                None => (free_port()?, BTreeSet::new()),
            };
            state.port = Some(port);
            state.applied = applied;
        }
        let port = state.port.context("the live-view reaction has a port")?;
        *state.open.entry(component.to_string()).or_default() += 1;
        if let Err(error) = sync(state, &core, port).await {
            release(state, component);
            return Err(error);
        }
        drop(instances);
        Ok(LiveView {
            views: self.clone(),
            instance_id: instance_id.to_string(),
            core,
            component: component.to_string(),
            port,
        })
    }

    async fn close(&self, instance_id: &str, core: &DrasiLib, component: &str) {
        {
            let mut instances = self.instances.lock().await;
            let Some(state) = instances.get_mut(instance_id) else {
                return;
            };
            release(state, component);
        }
        tokio::time::sleep(RELEASE_AFTER).await;
        let mut instances = self.instances.lock().await;
        let Some(state) = instances.get_mut(instance_id) else {
            return;
        };
        let Some(port) = state.port else {
            return;
        };
        if let Err(error) = sync(state, core, port).await {
            log::warn!(
                "The live views of instance '{instance_id}' could not be updated: {error:#}"
            );
        }
    }
}

fn release(state: &mut InstanceViews, component: &str) {
    if let Some(count) = state.open.get_mut(component) {
        *count -= 1;
        if *count == 0 {
            state.open.remove(component);
        }
    }
}

/// Changes the reaction's inputs to the components with an open view, when
/// they differ, and waits until the graph has applied the change. A newly
/// opened view's component is read at once; a closed one's input goes at
/// the next change. With no open view the reaction, which reads at least
/// one input, is removed; its secret store stays.
async fn sync(state: &mut InstanceViews, core: &DrasiLib, port: u16) -> Result<()> {
    let wanted: BTreeSet<String> = state.open.keys().cloned().collect();
    if wanted == state.applied {
        return Ok(());
    }
    let change = if wanted.is_empty() {
        HostChange {
            owner: LIVE_VIEW_OWNER.into(),
            put: GraphDefinition::new(),
            remove: vec![LIVE_VIEW_REACTION.into()],
        }
    } else {
        HostChange {
            owner: LIVE_VIEW_OWNER.into(),
            put: entry(&wanted, port)?,
            remove: Vec::new(),
        }
    };
    let outcome = core
        .apply_host_change(change, None, None)
        .await
        .context("the live-view reaction could not be changed")?;
    state.applied = wanted;
    applied(core, outcome.receipt.revision).await
}

/// The live-view reaction reading `inputs`, listening on `port` and
/// requiring the token of the Server's own secret store, which it declares.
fn entry(inputs: &BTreeSet<String>, port: u16) -> Result<GraphDefinition> {
    let mut put = GraphDefinition::new();
    put.secret_stores.insert(
        LIVE_VIEW_SECRETS.into(),
        serde_json::from_value(serde_json::json!({
            "kind": "drasi.secret-store/application",
            "description": "Drasi Server's live-view token, new at every start",
        }))?,
    );
    let config = serde_json::json!({
        "host": "127.0.0.1",
        "port": port,
        "authToken": format!("${{secret:{LIVE_VIEW_SECRETS}/{LIVE_VIEW_TOKEN}}}"),
        "allowQueryToken": false,
    });
    put.reactions.insert(
        LIVE_VIEW_REACTION.into(),
        ComponentEntry {
            kind: SSE_REACTION_KIND.into(),
            description: Some(
                "Drasi Server's live views: the components the Web UI and the VS Code extension show"
                    .into(),
            ),
            inputs: inputs
                .iter()
                .map(|input| InputEntry::Name(input.clone()))
                .collect(),
            config: serde_json::from_value(config)?,
            ..ComponentEntry::default()
        },
    );
    Ok(put)
}

/// Waits until the graph has applied revision `revision`.
async fn applied(core: &DrasiLib, revision: u64) -> Result<()> {
    tokio::time::timeout(APPLY_TIMEOUT, async {
        loop {
            let status = core.management_status().await?;
            if status.revision >= revision && status.applied {
                return Ok::<_, anyhow::Error>(());
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .context("the live-view reaction did not take its new inputs in time")?
}

/// The port and inputs of the live-view reaction the instance already has,
/// for example from its durable configuration store.
fn stored(core: &DrasiLib) -> Result<Option<(u16, BTreeSet<String>)>> {
    let desired = core.desired_configuration()?.desired;
    let Some(reaction) = desired
        .topology
        .components
        .iter()
        .find(|component| component.name.as_str() == LIVE_VIEW_REACTION)
    else {
        return Ok(None);
    };
    let ComponentConstruction::Factory(specification) = &reaction.construction else {
        return Ok(None);
    };
    let Some(port) = specification
        .configuration
        .get("port")
        .and_then(ConfigurationValue::literal)
        .and_then(|port| port.as_u64())
        .and_then(|port| u16::try_from(port).ok())
    else {
        return Ok(None);
    };
    let id = reaction.descriptor.id();
    let inputs = desired
        .topology
        .relationships
        .iter()
        .filter(|edge| &edge.definition.to.component == id)
        .filter_map(|edge| {
            desired
                .topology
                .components
                .iter()
                .find(|component| component.descriptor.id() == &edge.definition.from.component)
                .map(|component| component.name.to_string())
        })
        .collect();
    Ok(Some((port, inputs)))
}

/// A loopback port free now, for the reaction's listener.
fn free_port() -> Result<u16> {
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0))
        .context("no loopback port is free for the live-view reaction")?;
    Ok(listener.local_addr()?.port())
}

/// Splits a server-sent event stream into whole events and keeps those a
/// view of one component needs: frames of its alias, heartbeats and
/// comments.
#[derive(Default)]
pub struct EventFilter {
    pending: Vec<u8>,
}

impl EventFilter {
    /// The complete events of `chunk` (and of what came before it) that a
    /// view of `alias` receives, each with its terminating blank line.
    pub fn push(&mut self, chunk: &[u8], alias: &str) -> Vec<u8> {
        self.pending.extend_from_slice(chunk);
        let mut kept = Vec::new();
        while let Some((end, length)) = boundary(&self.pending) {
            let event: Vec<u8> = self.pending.drain(..end + length).collect();
            if keeps(&event[..end], alias) {
                kept.extend_from_slice(&event);
            }
        }
        kept
    }
}

/// The end of the first event in `buffer` and the length of the blank line
/// that ends it.
fn boundary(buffer: &[u8]) -> Option<(usize, usize)> {
    let mut index = 0;
    while index + 1 < buffer.len() {
        if buffer[index] == b'\n' && buffer[index + 1] == b'\n' {
            return Some((index, 2));
        }
        if buffer[index..].starts_with(b"\r\n\r\n") {
            return Some((index, 4));
        }
        index += 1;
    }
    None
}

fn keeps(event: &[u8], alias: &str) -> bool {
    let text = String::from_utf8_lossy(event);
    let data: Vec<&str> = text
        .lines()
        .filter_map(|line| line.strip_prefix("data:"))
        .map(|line| line.strip_prefix(' ').unwrap_or(line))
        .collect();
    if data.is_empty() {
        return true;
    }
    match serde_json::from_str::<serde_json::Value>(&data.join("\n")) {
        Ok(frame) => {
            frame.get("type").and_then(|kind| kind.as_str()) == Some("heartbeat")
                || frame
                    .get("output")
                    .and_then(|output| output.get("alias"))
                    .and_then(|value| value.as_str())
                    == Some(alias)
        }
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::EventFilter;

    #[test]
    fn a_view_receives_the_frames_of_its_alias_heartbeats_and_comments() {
        let mut filter = EventFilter::default();
        let orders = r#"data: {"output":{"alias":"orders"},"changes":[]}"#;
        let other = r#"data: {"output":{"alias":"other"},"changes":[]}"#;
        let heartbeat = r#"data: {"type":"heartbeat","ts":1}"#;
        let stream = format!("{orders}\n\n{other}\n\n: keep-alive\n\n{heartbeat}\n\n{orders}");
        let (first, rest) = stream.split_at(10);
        assert!(filter.push(first.as_bytes(), "orders").is_empty());
        let kept = String::from_utf8(filter.push(rest.as_bytes(), "orders")).unwrap();
        assert_eq!(kept, format!("{orders}\n\n: keep-alive\n\n{heartbeat}\n\n"));
        let kept = String::from_utf8(filter.push(b"\r\n\r\n", "orders")).unwrap();
        assert_eq!(kept, format!("{orders}\r\n\r\n"));
    }
}
