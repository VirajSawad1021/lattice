//! IPC commands for the managed Episteme ATMS sidecar and loopback APIs.

use super::{current_root, maybe_pinned_root, pinned_root, run_blocking};
use crate::app_state::AppState;
use crate::episteme::{ensure_lattice_workspace, EpistemeRuntime, EpistemeStatus};
use serde_json::{json, Value};
use std::path::PathBuf;
use tauri::{State, Window};

#[tauri::command]
pub async fn episteme_ensure_workspace(
    state: State<'_, AppState>, window: Window, project_root: Option<String>,
) -> Result<bool, String> {
    let root = match project_root {
        Some(ref p) => pinned_root(&state, &window, p, "configuring Episteme")?,
        None => current_root(&state, &window)?,
    };
    run_blocking("Configuring Episteme workspace", move || ensure_lattice_workspace(&root)).await
}

#[tauri::command]
pub async fn episteme_start(
    state: State<'_, AppState>, runtime: State<'_, EpistemeRuntime>, window: Window,
    workspace_root: Option<String>,
) -> Result<EpistemeStatus, String> {
    let root = maybe_pinned_root(
        &state,
        &window,
        workspace_root.as_deref(),
        "Episteme sidecar could start",
    )?;
    let rt = runtime.inner().clone();
    run_blocking("Starting Episteme sidecar", move || rt.start(&root)).await
}

#[tauri::command]
pub async fn episteme_status(runtime: State<'_, EpistemeRuntime>) -> Result<EpistemeStatus, String> {
    Ok(runtime.status())
}

#[tauri::command]
pub async fn episteme_stop(runtime: State<'_, EpistemeRuntime>) -> Result<(), String> {
    let rt = runtime.inner().clone();
    run_blocking("Stopping Episteme sidecar", move || {
        rt.stop();
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn episteme_verify_text(
    state: State<'_, AppState>, runtime: State<'_, EpistemeRuntime>, window: Window,
    project_root: Option<String>, text: String, strict_tier: Option<bool>,
    check_citations: Option<bool>,
) -> Result<Value, String> {
    let root = maybe_pinned_root(
        &state,
        &window,
        project_root.as_deref(),
        "claim verification could run",
    )?;
    let rt = runtime.inner().clone();
    run_blocking("Verifying claims with Episteme", move || {
        rt.post_json(
            Some(&root),
            "/api/verify/text",
            json!({
                "text": text,
                "strict_tier": strict_tier.unwrap_or(true),
                "check_citations": check_citations.unwrap_or(false),
            }),
        )
    })
    .await
}

#[tauri::command]
pub async fn episteme_get_claim(
    state: State<'_, AppState>, runtime: State<'_, EpistemeRuntime>, window: Window,
    project_root: Option<String>, claim_id: String,
) -> Result<Value, String> {
    let root: Option<PathBuf> = match project_root {
        Some(ref p) => Some(pinned_root(&state, &window, p, "loading claim details")?),
        None => current_root(&state, &window).ok(),
    };
    let clean_id: String = claim_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    if clean_id.is_empty() {
        return Err("Invalid Episteme claim ID.".to_string());
    }
    let rt = runtime.inner().clone();
    run_blocking("Fetching Episteme claim details", move || {
        rt.get_json(root.as_deref(), &format!("/api/claims/{clean_id}"))
    })
    .await
}

#[tauri::command]
pub async fn episteme_ingest_paper(
    state: State<'_, AppState>, runtime: State<'_, EpistemeRuntime>, window: Window,
    project_root: Option<String>, identifier: String, title: Option<String>,
    text: Option<String>, create_claims: Option<bool>, check_retraction: Option<bool>,
) -> Result<Value, String> {
    let root = maybe_pinned_root(
        &state,
        &window,
        project_root.as_deref(),
        "ingesting paper into Episteme",
    )?;
    let rt = runtime.inner().clone();
    run_blocking("Ingesting paper into Episteme", move || {
        rt.post_json(
            Some(&root),
            "/api/ingest/paper",
            json!({
                "identifier": identifier,
                "title": title.unwrap_or_default(),
                "text": text,
                "create_claims": create_claims.unwrap_or(true),
                "check_retraction": check_retraction.unwrap_or(true),
            }),
        )
    })
    .await
}
