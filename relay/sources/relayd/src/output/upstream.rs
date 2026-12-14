// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2019-2020 Normation SAS

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::anyhow;
use reqwest::{Body, Url};
use secrecy::{ExposeSecret, SecretString};
use tracing::{debug, instrument};

use crate::{Error, JobConfig, error::RudderError, processing::inventory::InventoryType};

#[instrument(name = "upstream", level = "debug", skip(job_config))]
pub async fn send_report(job_config: Arc<JobConfig>, path: PathBuf) -> Result<(), Error> {
    forward_file(
        job_config.clone(),
        "reports",
        path,
        // upstream is selected at this point, so validation must have detected None password
        job_config
            .cfg
            .output
            .upstream
            .password
            .as_ref()
            .unwrap()
            .clone(),
    )
    .await
}

#[instrument(name = "upstream", level = "debug", skip(job_config))]
pub async fn send_inventory(
    job_config: Arc<JobConfig>,
    path: PathBuf,
    inventory_type: InventoryType,
) -> Result<(), Error> {
    forward_file(
        job_config.clone(),
        match inventory_type {
            InventoryType::New => "inventories",
            InventoryType::Update => "inventory-updates",
        },
        path,
        match inventory_type {
            InventoryType::New => job_config.cfg.output.upstream.default_password.clone(),
            // upstream is selected at this point, so validation must have detected None password
            InventoryType::Update => job_config
                .cfg
                .output
                .upstream
                .password
                .as_ref()
                .unwrap()
                .clone(),
        },
    )
    .await
}

async fn forward_file(
    job_config: Arc<JobConfig>,
    endpoint: &str,
    path: PathBuf,
    password: SecretString,
) -> Result<(), Error> {
    let content = tokio::fs::read(path.clone()).await?;

    let client = job_config.upstream_client.read().await.inner().clone();

    let result = client
        .put(upstream_file_url(
            &job_config.cfg.upstream_url(),
            endpoint,
            &path,
        )?)
        .basic_auth(
            &job_config.cfg.output.upstream.user,
            Some(&password.expose_secret()),
        )
        .body(Body::from(content))
        .send()
        .await;

    result
        // HTTP error -> Err()
        .and_then(|r| r.error_for_status())
        .map(|r| debug!("Server response: {:#?}", r))?;
    Ok(())
}

/// URL of `path` on the upstream `endpoint`.
///
/// The file name is chosen by whoever uploaded the file (it is the name used in the WebDAV
/// PUT), so it is added as a single path segment, which the URL builder encodes: `?`, `#`,
/// `%`, `/` or `\` in it can't cut the path, be decoded upstream or leave the endpoint.
fn upstream_file_url(upstream_url: &str, endpoint: &str, path: &Path) -> Result<Url, Error> {
    let file_name = path
        .file_name()
        .ok_or_else(|| RudderError::InvalidFile(path.to_path_buf()))?
        .to_str()
        .ok_or(RudderError::InvalidFileName)?;
    let mut url = Url::parse(upstream_url)?;
    url.path_segments_mut()
        .map_err(|()| anyhow!("upstream URL '{upstream_url}' cannot be a base"))?
        .pop_if_empty()
        .push(endpoint)
        .push(file_name);
    Ok(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The URL actually sent upstream for a received file name
    fn upstream_url_for(file_name: &str) -> Url {
        let path = PathBuf::from("/var/rudder/inventories/accepted-nodes-updates").join(file_name);
        // same format as `Configuration::upstream_url`
        upstream_file_url("https://server:443/", "inventory-updates", &path).unwrap()
    }

    #[test]
    fn it_keeps_regular_inventory_names() {
        let url = upstream_url_for("node1-6f3a2c1e-0b4d-4f5e-9a8b-1c2d3e4f5a6b.ocs.sign");
        assert_eq!(
            url.path(),
            "/inventory-updates/node1-6f3a2c1e-0b4d-4f5e-9a8b-1c2d3e4f5a6b.ocs.sign"
        );
    }

    #[test]
    fn it_cannot_leave_the_endpoint_or_add_a_query() {
        for name in [
            "a?b.xml",
            "a#b.xml",
            "a%41b.xml",
            "a%2fb.xml",
            "..\\..\\x.xml",
            "..\\rudder\\api\\x.xml",
            "%2e%2e\\reports\\x.xml",
            "\\\\evil.com\\x.xml",
            "a@evil.com.xml",
            "a b.xml",
        ] {
            let url = upstream_url_for(name);
            assert_eq!(url.host_str(), Some("server"), "{name}");
            assert_eq!(url.query(), None, "{name}");
            assert_eq!(url.fragment(), None, "{name}");
            let segments: Vec<_> = url.path_segments().unwrap().collect();
            assert_eq!(segments.len(), 2, "{name}: {segments:?}");
            assert_eq!(segments[0], "inventory-updates", "{name}");
            // decoding the last segment gives back the original file name
            assert_eq!(
                percent_encoding::percent_decode_str(segments[1])
                    .decode_utf8()
                    .unwrap(),
                name
            );
        }
    }

    #[test]
    #[cfg(unix)]
    fn it_rejects_non_utf8_file_names() {
        use std::{ffi::OsStr, os::unix::ffi::OsStrExt};

        let path = Path::new("/tmp").join(OsStr::from_bytes(b"inv\xff.xml"));
        assert!(upstream_file_url("https://server:443/", "inventory-updates", &path).is_err());
    }

    #[test]
    fn it_rejects_paths_without_file_name() {
        assert!(
            upstream_file_url(
                "https://server:443/",
                "inventory-updates",
                Path::new("/tmp/..")
            )
            .is_err()
        );
    }
}
