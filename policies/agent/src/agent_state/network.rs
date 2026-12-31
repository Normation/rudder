// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS
use crate::config::{AgentConf, Host, PolicyParams, PolicyServer, Proxy};
use anyhow::Result;

/// How the agent reaches its policy server over HTTPS
#[derive(Debug, Clone, PartialEq)]
pub struct NetworkSettings {
    pub host: Host,
    /// `None` for the default HTTPS port
    pub https_port: Option<u16>,
    /// `None` to use no proxy at all, even if the system has one
    pub https_proxy: Option<Proxy>,
}

impl NetworkSettings {
    /// The local configuration takes priority over what the server sent
    pub(super) fn resolve(
        policy_server: PolicyServer,
        conf: &AgentConf,
        params: Option<&PolicyParams>,
    ) -> Result<Self> {
        Ok(Self {
            host: match &conf.server {
                Some(server) => server.parse()?,
                None => policy_server.host,
            },
            https_port: match (conf.https_port, params) {
                (None, Some(params)) => params.https_policy_distribution_port()?,
                (port, _) => port,
            },
            https_proxy: conf.https_proxy.clone(),
        })
    }

    pub fn url(&self, endpoint: &str) -> String {
        let host = &self.host;
        match self.https_port {
            Some(port) => format!("https://{host}:{port}{endpoint}"),
            None => format!("https://{host}{endpoint}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    const PARAMS: &str = r#"{"HTTPS_POLICY_DISTRIBUTION_PORT": "4443"}"#;

    #[rstest]
    #[case::default(None, None, "https://policy.example.com/e")]
    #[case::port_from_policies(None, Some(PARAMS), "https://policy.example.com:4443/e")]
    #[case::local_port_first(
        Some("https_port=8443"),
        Some(PARAMS),
        "https://policy.example.com:8443/e"
    )]
    #[case::local_server_first(Some("server=local"), Some(PARAMS), "https://local:4443/e")]
    fn resolves_the_url(
        #[case] conf: Option<&str>,
        #[case] params: Option<&str>,
        #[case] expected: &str,
    ) {
        let params: Option<PolicyParams> = params.map(|p| p.parse().unwrap());
        let network = NetworkSettings::resolve(
            // This port is for the CFEngine protocol
            "policy.example.com:5309".parse().unwrap(),
            &conf.map(|c| c.parse().unwrap()).unwrap_or_default(),
            params.as_ref(),
        )
        .unwrap();
        assert_eq!(network.url("/e"), expected);
    }
}
