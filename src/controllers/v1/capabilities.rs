//! `GET /api/v1/capabilities` — what this installation can actually do.

use axum::Json;
use axum::extract::State;
use serde::Serialize;

use crate::config::support::{MediaSupport, ParserSupport};
use crate::config::tools::Capabilities;
use crate::state::AppState;

/// Detected tools, effective media allow-lists and the parser matrix.
///
/// The frontend and operators get everything in one response, so a missing
/// codec or binary is diagnosable without reading startup logs.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CapabilitiesResponse {
    pub tools: Capabilities,
    pub media: MediaSupport,
    pub parsers: Vec<ParserSupport>,
}

pub async fn get_capabilities(State(state): State<AppState>) -> Json<CapabilitiesResponse> {
    let parsers = state.config.support.parsers(state.capabilities);
    Json(CapabilitiesResponse {
        tools: state.capabilities,
        media: state.config.support.clone(),
        parsers,
    })
}
