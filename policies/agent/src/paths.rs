// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS
use serde::Serialize;
use std::path::PathBuf;

#[derive(Debug, Serialize)]
pub struct Paths {
    pub node_id: PathBuf,
    pub policy_server: PathBuf,
    pub agent_conf: PathBuf,
    pub rudder_json: PathBuf,
    pub disable_agent: PathBuf,
    pub build_info: PathBuf,
    pub force_audit: PathBuf,
    pub policy_server_hash: PathBuf,
    pub policy_server_ca: PathBuf,
    pub bin_folder: PathBuf,
    pub http_cert: PathBuf,
    pub http_key: PathBuf,
    pub agent_cert: PathBuf,
    pub agent_key: PathBuf,
    pub agent_modified_files: PathBuf,
    // Only used in testing
    pub root: PathBuf,
}

impl Paths {
    pub fn unix() -> Self {
        let var = PathBuf::from("/var/rudder/");
        let opt = PathBuf::from("/opt/rudder/");
        Self {
            node_id: opt.join("etc/uuid.hive"),
            force_audit: opt.join("etc/force-audit-agent"),
            policy_server_hash: var.join("lib/ssl/policy_server_hash"),
            disable_agent: opt.join("etc/disable-agent"),
            agent_conf: opt.join("etc/agent.conf"),
            policy_server: var.join("cfengine-community/policy_server.dat"),
            policy_server_ca: var.join("lib/ssl/policy_server_ca.pem"),
            rudder_json: var.join("cfengine-community/inputs/rudder.json"),
            build_info: var.join("share/versions/rudder-agent-version"),
            bin_folder: opt.join("bin"),
            http_cert: opt.join("etc/ssl/agent-http.cert"),
            http_key: opt.join("etc/ssl/agent-http.key"),
            agent_cert: opt.join("etc/ssl/agent.cert"),
            agent_key: var.join("cfengine-community/ppkeys/localhost.priv"),
            agent_modified_files: var.join("modified-files"),
            root: var,
        }
    }

    pub fn windows() -> Self {
        let root = PathBuf::from(r"C:\Program Files\Rudder");
        Self {
            node_id: root.join("etc/uuid.hive"),
            force_audit: root.join("etc/force-audit-agent"),
            policy_server_hash: root.join("lib/ssl/policy_server_hash"),
            policy_server_ca: root.join("lib/ssl/policy_server_ca.pem"),
            disable_agent: root.join("etc/disable-agent"),
            agent_conf: root.join("etc/agent.conf"),
            policy_server: root.join("etc/policy-server.conf"),
            rudder_json: root.join("policy/rudder.json"),
            build_info: root.join("etc/build-info.json"),
            bin_folder: root.join("bin"),
            http_cert: root.join("etc/ssl/agent-http.cert"),
            http_key: root.join("etc/ssl/agent-http.key"),
            agent_cert: root.join("etc/ssl/localhost.cert"),
            agent_key: root.join("etc/ssl/localhost.priv"),
            agent_modified_files: root.join("modified-files"),
            root,
        }
    }
}
