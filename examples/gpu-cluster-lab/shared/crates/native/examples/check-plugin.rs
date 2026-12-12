use anyhow::{Context, Result};
fn main() -> Result<()> {
    let path = std::env::args_os()
        .nth(1)
        .context("usage: check-plugin <plugin-library>")?;
    let plugin = drasi_host_sdk::plugins::load(std::path::PathBuf::from(path))?;
    let mut names = plugin
        .metadata()
        .factories
        .iter()
        .map(|factory| factory.implementation.name.to_string())
        .collect::<Vec<_>>();
    names.sort();
    anyhow::ensure!(
        names
            == [
                "gpu.lab/configuration",
                "gpu.lab/placement-planner",
                "gpu.lab/plan-writer",
                "gpu.lab/runtime-status",
                "gpu.lab/telemetry-simulator",
            ],
        "plugin factory catalog mismatch: {names:?}"
    );
    println!("The host loaded all five GPU lab components through the plugin ABI.");
    Ok(())
}
