// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2025 Normation SAS
use crate::AgentState;
use anyhow::anyhow;
use std::fmt;
use tracing::warn;
fn show<T: fmt::Display>(v: Option<T>) -> String {
    match v {
        None => "".to_string(),
        Some(x) => format!("{x}"),
    }
}

pub fn run_agent_info(state: AgentState) -> Result<(), anyhow::Error> {
    let hostname = hostname::get()?
        .into_string()
        .map_err(|_| anyhow!("Non-UTF8 hostname"))?;
    let uuid = state.node_id().load()?;
    let policy_server = state.policy_server().load()?;
    let policy_params = state.policy_params().load()?;
    if policy_params.is_none() {
        warn!("The policy parameters seems empty. Please run `rudder agent update`");
    }
    let build_info = state.build_info().load()?;
    if build_info.is_none() {
        warn!("The build info file seems empty. Try to reinstall the rudder-agent package");
    }

    println!("General");
    println!("           Hostname: {}", hostname);
    println!("               UUID: {}", show(uuid));
    println!("      Policy server: {}", show(policy_server));
    println!(
        "               Role: {}",
        show(policy_params.as_ref().and_then(|x| x.node_kind()))
    );
    println!(
        "            Version: {}",
        show(build_info.as_ref().and_then(|x| x.version()))
    );
    println!(
        "        MSI Version: {}",
        show(build_info.as_ref().and_then(|x| x.msi_version()))
    );

    println!("Policies");
    println!("             Status: {}", state.disable().is_set());
    println!(
        "        Report mode: {}",
        show(policy_params.as_ref().and_then(|x| x.report_mode()))
    );
    println!(
        "       Run interval: {} min",
        show(policy_params.as_ref().and_then(|x| x.run_interval()))
    );
    // println!("           Next run: {}", state.next_run.format("%Y-%m-%dT%H:%M:%S%:z"));
    // println!("     Inventory time: {}", state.inventory_time.format("%Y-%m-%dT%H:%M:%S%:z"));
    // println!("  Forced audit mode: {}", state.forced_audit_mode);
    println!(
        "   Configuration id: {}",
        show(policy_params.as_ref().and_then(|x| x.config_id()))
    );
    // println!("     Policy updated: {}", state.policy_updated.format("%Y-%m-%dT%H:%M:%S%:z"));
    // println!("     Inventory sent: {}", state.inventory_sent.format("%Y-%m-%dT%H:%M:%S%:z"));

    // println!("Key/Certificate");
    // println!("  Cert. fingerprint: {}", state.cert_fingerprint);
    // println!("     Cert. creation: {}", state.cert_creation.format("%Y-%m-%dT%H:%M:%S%:z"));
    // println!("   Cert. expiration: {}", state.cert_expiration.format("%Y-%m-%dT%H:%M:%S%:z"));
    Ok(())
}
