// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS

//! The MCP server and its tools, one module per tool, plus what several share (`node`,
//! `policy_mode`, `technique`).
//!
//! Each tool's Rudder API calls and the rights they need are listed in `DESIGN.md` (Rudder
//! rights): update it with the tool.

mod get_current_account;
mod get_node;
mod get_node_compliance;
mod get_node_policies;
mod get_server_info;
mod get_technique;
mod list_nodes;
mod node;
mod policy_mode;
mod render_template;
mod technique;

use anyhow::{Context, ensure};
use axum::http::request::Parts;
use rmcp::{
    ErrorData, RoleServer, ServerHandler,
    handler::server::{router::tool::ToolRouter, tool::ToolCallContext},
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation,
        ServerCapabilities, ServerConfig,
    },
    prompt_handler,
    service::RequestContext,
    tool_handler,
};
use serde::de::DeserializeOwned;

use crate::{
    api::Envelope,
    auth::{self, Caller},
};

/// The MCP server, built for each request
#[derive(Debug, Clone)]
pub struct Rudder;

impl Rudder {
    /// Each tool module has its own router
    fn tool_router() -> ToolRouter<Self> {
        Self::get_current_account_router()
            + Self::get_server_info_router()
            + Self::get_node_router()
            + Self::get_node_policies_router()
            + Self::get_node_compliance_router()
            + Self::list_nodes_router()
            + Self::get_technique_router()
            + Self::render_template_router()
    }
}

#[tool_handler]
#[prompt_handler]
impl ServerHandler for Rudder {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(
            ServerCapabilities::builder()
                .enable_tools()
                .enable_prompts()
                .build(),
        )
        // Shown by clients. rmcp's default is its own crate, as it is built from its build env
        .with_server_info(
            Implementation::new(env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"))
                .with_title("Rudder"),
        )
    }

    /// Only tool calls are authenticated, before reaching the tool: a client can connect, list
    /// the tools and get the prompts without a token, or while Rudder is unreachable.
    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        mut context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let parts = context
            .extensions
            .get_mut::<Parts>()
            .ok_or_else(|| ErrorData::internal_error("no HTTP request", None))?;
        auth::record_tool_call(parts, &request.name);
        if let Err(e) = auth::authenticate(parts).await {
            return Ok(CallToolResult::error(vec![ContentBlock::text(e)]).into());
        }
        Self::tool_router()
            .call(ToolCallContext::new(self, request, context))
            .await
    }
}

/// The caller, always inserted by `auth::authenticate` before a tool runs
fn caller(parts: &Parts) -> Result<&Caller, String> {
    parts
        .extensions
        .get::<Caller>()
        .ok_or_else(|| "no caller in request".to_owned())
}

/// Context of the errors on a Rudder answer that does not have the expected shape: the API changed
const UNEXPECTED: &str = "unexpected Rudder API response";

/// The `data` of a Rudder API response body
fn data<T: DeserializeOwned>(body: &str) -> anyhow::Result<T> {
    Ok(serde_json::from_str::<Envelope<T>>(body)
        .context(UNEXPECTED)?
        .data)
}

/// A failed tool call, shown to the model as the tool result: e.g. a 403 when the caller lacks
/// the right, so it can tell the user
fn tool_error(error: anyhow::Error) -> String {
    // `{:#}` shows the cause chain
    format!("{error:#}")
}

/// An identifier as one segment of an API path. The REST client splits paths on '/'.
fn segment(id: &str) -> anyhow::Result<&str> {
    ensure!(
        !matches!(id, "" | "." | "..") && !id.contains('/'),
        "{UNEXPECTED}: invalid identifier"
    );
    Ok(id)
}
