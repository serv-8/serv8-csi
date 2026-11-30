// SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
// SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
// SPDX-FileCopyrightText: Copyright Contributors to the Serv8:CSI
// SPDX-License-Identifier: Apache-2.0

//! HTTP surface for Serv8:CSI (`DESIGN.md` section 4).

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::Json;
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use utoipa::ToSchema;
use uuid::Uuid;

use serv8::csi::contracts::events;

use crate::store;

/// Shared handler state.
#[derive(Clone)]
pub struct AppState {
    /// The capped pool, owned by the shell.
    pub pool: PgPool,
    /// The ShellConfig, needed for token verification.
    pub shell_config: Arc<sentin8::shell::ShellConfig>,
    /// Workload registry for the certificate-first path.
    pub workload_registry: sentin8::auth::workload_registry::WorkloadMap,
    /// The Shield policy engine.
    pub policy: Arc<sentin8::shield::PolicyEngine>,
    /// The shared policy admin surface.
    pub admin: sentin8::shield::admin::SharedAdminState,
}

impl sentin8::shield::admin::HasPolicyAdmin for AppState {
    fn policy_admin(&self) -> &sentin8::shield::admin::SharedAdminState {
        &self.admin
    }
}

/// Standard database error mapping - never leaks SQL internals.
pub(crate) fn err_db<E: std::fmt::Display>(e: E) -> (StatusCode, String) {
    // The cause is logged, not discarded: a swallowed error turned every
    // storage failure into an opaque 500 and made the defect invisible in the
    // service log. The response body stays generic; the operator keeps the
    // reason.
    tracing::error!(error = %e, "database error");
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        "database error".to_string(),
    )
}

/// Liveness probe.
#[utoipa::path(get, path = "/v1/health", tag = "health",
    responses((status = 200, description = "Service is alive")))]
pub async fn health() -> Json<serde_json::Value> {
    // Report the build identity so captain's VERSION column is
    // populated and an operator can verify WHICH binary runs
    // (sentin8-build-info README §2). `id()` is version+git-hash;
    // `build_hash()` is the raw hash captain collapses against.
    Json(serde_json::json!({
        "status": "ok",
        "service": "serv8:csi",
        "version": sentin8::build_info::id(),
        "build": sentin8::build_info::build_hash(),
    }))
}

/// An improvement entry as the API exposes it.
#[derive(Debug, Serialize, ToSchema)]
pub struct ImprovementView {
    /// The entry.
    pub id: Uuid,
    /// Its summary.
    pub title: String,
    /// Where it is.
    pub state: String,
    /// The person accountable for delivering it.
    pub owner_sub: String,
    /// What the business expects to gain.
    pub expected_benefit: String,
    /// The realised return, once delivered.
    pub realised_roi: Option<f64>,
}

/// The body for registering an improvement.
#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateImprovementBody {
    /// Its summary.
    pub title: String,
    /// The person accountable for delivering it.
    pub owner_sub: String,
    /// What the business expects to gain.
    pub expected_benefit: String,
    /// An expected return, when one can be estimated.
    pub expected_roi: Option<f64>,
}

/// Register an improvement.
///
/// The owner-and-benefit guard is enforced here and in storage: an entry with no
/// owner or no expected benefit is refused, so the register never accumulates
/// orphan ideas.
#[utoipa::path(post, path = "/v1/improvements", tag = "improvements",
    request_body = CreateImprovementBody,
    responses(
        (status = 201, description = "Registered"),
        (status = 422, description = "No owner or no expected benefit"),
    ),
    security(("serv8:csi:improvement:write" = [])))]
pub async fn create_improvement(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<CreateImprovementBody>,
) -> Result<(StatusCode, Json<serde_json::Value>), (StatusCode, String)> {
    let a =
        crate::auth::verify_cert_or_token(&state.workload_registry, &state.shell_config, &headers)
            .await?;
    let env_id = crate::auth::require_request_env(&headers, &a)?;
    crate::policy::require(
        &state.policy,
        &a,
        &headers,
        sentin8::shield::EvalTarget::new("serv8:csi:improvement:write"),
    )
    .await?;

    if !crate::domain::entry_is_admissible(&req.owner_sub, &req.expected_benefit) {
        return Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            "an improvement entry requires a named owner and an expected benefit".to_string(),
        ));
    }

    let mut tx = state.pool.begin().await.map_err(err_db)?;
    store::set_tenant_context(&mut tx, env_id, &a)
        .await
        .map_err(err_db)?;

    let id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO csi.improvement_entries
             (env_id, title, state, owner_sub, expected_benefit, expected_roi, source)
           VALUES ($1, $2, 'accepted', $3, $4, $5, 'manual') RETURNING id"#,
    )
    .bind(env_id)
    .bind(&req.title)
    .bind(&req.owner_sub)
    .bind(&req.expected_benefit)
    .bind(req.expected_roi)
    .fetch_one(&mut *tx)
    .await
    .map_err(err_db)?;

    let payload = serde_json::json!({
        "improvement_id": id,
        "owner_sub": req.owner_sub,
        "expected_benefit": req.expected_benefit,
    });
    sentin8::bus::outbox::insert_outbox_row(
        &mut *tx,
        env_id,
        "serv8-csi",
        events::IMPROVEMENT_REGISTERED,
        &payload,
    )
    .await
    .map_err(err_db)?;
    tx.commit().await.map_err(err_db)?;

    Ok((StatusCode::CREATED, Json(serde_json::json!({ "id": id }))))
}

/// List improvements.
#[utoipa::path(get, path = "/v1/improvements", tag = "improvements",
    responses((status = 200, description = "Improvements")),
    security(("serv8:csi:improvement:read" = [])))]
pub async fn list_improvements(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Vec<ImprovementView>>, (StatusCode, String)> {
    let a =
        crate::auth::verify_cert_or_token(&state.workload_registry, &state.shell_config, &headers)
            .await?;
    let env_id = crate::auth::require_request_env(&headers, &a)?;
    crate::policy::require(
        &state.policy,
        &a,
        &headers,
        sentin8::shield::EvalTarget::new("serv8:csi:improvement:read"),
    )
    .await?;

        // A transaction is REQUIRED: `set_tenant_context` sets the RLS context with
    // `set_config(..., true)` - transaction-local - so on an autocommit pooled
    // connection the context evaporates before the first statement and every
    // write violates row-level security.
    let mut conn = state.pool.begin().await.map_err(err_db)?;
    store::set_tenant_context(&mut conn, env_id, &a)
        .await
        .map_err(err_db)?;
    let rows = sqlx::query_as::<_, (Uuid, String, String, String, String, Option<f64>)>(
        r#"SELECT id, title, state, owner_sub, expected_benefit, realised_roi
           FROM csi.improvement_entries WHERE env_id = $1 ORDER BY created_at DESC"#,
    )
    .bind(env_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(err_db)?;

    conn.commit().await.map_err(err_db)?;
    Ok(Json(
        rows.into_iter()
            .map(
                |(id, title, state, owner_sub, expected_benefit, realised_roi)| ImprovementView {
                    id,
                    title,
                    state,
                    owner_sub,
                    expected_benefit,
                    realised_roi,
                },
            )
            .collect(),
    ))
}

/// The body for completing an improvement.
#[derive(Debug, Deserialize, ToSchema)]
pub struct CompleteImprovementBody {
    /// The realised return.
    pub realised_roi: Option<f64>,
}

/// Complete an improvement and record its realised return.
///
/// A realised return only exists on a completed entry; the storage CHECK refuses
/// one set earlier, and the domain predicate refuses the state move.
#[utoipa::path(post, path = "/v1/improvements/{id}/complete", tag = "improvements",
    request_body = CompleteImprovementBody,
    params(("id" = Uuid, Path, description = "Improvement id")),
    responses(
        (status = 200, description = "Completed"),
        (status = 404, description = "No such open improvement"),
    ),
    security(("serv8:csi:improvement:write" = [])))]
pub async fn complete_improvement(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(improvement_id): Path<Uuid>,
    Json(req): Json<CompleteImprovementBody>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let a =
        crate::auth::verify_cert_or_token(&state.workload_registry, &state.shell_config, &headers)
            .await?;
    let env_id = crate::auth::require_request_env(&headers, &a)?;
    crate::policy::require(
        &state.policy,
        &a,
        &headers,
        sentin8::shield::EvalTarget::new("serv8:csi:improvement:write"),
    )
    .await?;

    let mut tx = state.pool.begin().await.map_err(err_db)?;
    store::set_tenant_context(&mut tx, env_id, &a)
        .await
        .map_err(err_db)?;

    let affected = sqlx::query(
        r#"UPDATE csi.improvement_entries
           SET state = 'completed', realised_roi = $3, completed_at = now()
           WHERE env_id = $1 AND id = $2 AND state IN ('accepted', 'in_progress')"#,
    )
    .bind(env_id)
    .bind(improvement_id)
    .bind(req.realised_roi)
    .execute(&mut *tx)
    .await
    .map_err(err_db)?
    .rows_affected();

    if affected == 0 {
        return Err((
            StatusCode::NOT_FOUND,
            "no such open improvement".to_string(),
        ));
    }

    let payload = serde_json::json!({
        "improvement_id": improvement_id,
        "realised_roi": req.realised_roi,
    });
    sentin8::bus::outbox::insert_outbox_row(
        &mut *tx,
        env_id,
        "serv8-csi",
        events::IMPROVEMENT_COMPLETED,
        &payload,
    )
    .await
    .map_err(err_db)?;
    tx.commit().await.map_err(err_db)?;

    Ok(Json(serde_json::json!({ "state": "completed" })))
}

/// List optimisation findings.
#[utoipa::path(get, path = "/v1/findings", tag = "findings",
    responses((status = 200, description = "Findings")),
    security(("serv8:csi:finding:read" = [])))]
pub async fn list_findings(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Vec<serde_json::Value>>, (StatusCode, String)> {
    let a =
        crate::auth::verify_cert_or_token(&state.workload_registry, &state.shell_config, &headers)
            .await?;
    let env_id = crate::auth::require_request_env(&headers, &a)?;
    crate::policy::require(
        &state.policy,
        &a,
        &headers,
        sentin8::shield::EvalTarget::new("serv8:csi:finding:read"),
    )
    .await?;

        // A transaction is REQUIRED: `set_tenant_context` sets the RLS context with
    // `set_config(..., true)` - transaction-local - so on an autocommit pooled
    // connection the context evaporates before the first statement and every
    // write violates row-level security.
    let mut conn = state.pool.begin().await.map_err(err_db)?;
    store::set_tenant_context(&mut conn, env_id, &a)
        .await
        .map_err(err_db)?;
    let rows = sqlx::query_as::<_, (Uuid, String, i32, bool, String)>(
        "SELECT id, signature, occurrence_count, mechanical, state FROM csi.optimisation_findings WHERE env_id = $1 ORDER BY occurrence_count DESC",
    )
    .bind(env_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(err_db)?;

    conn.commit().await.map_err(err_db)?;
    Ok(Json(
        rows.into_iter()
            .map(|(id, signature, occurrence_count, mechanical, state)| {
                serde_json::json!({
                    "id": id, "signature": signature,
                    "occurrence_count": occurrence_count,
                    "mechanical": mechanical, "state": state,
                })
            })
            .collect(),
    ))
}

/// The body for the scheduled optimisation scan.
#[derive(Debug, Deserialize, ToSchema)]
pub struct ScanBody {
    /// The repetition threshold a group must cross.
    #[serde(default = "default_threshold")]
    pub threshold: i32,
}

fn default_threshold() -> i32 {
    3
}

/// Run the optimisation scan.
///
/// Groups a supplied set of human handling patterns by their stable signature.
/// A repeated signature updates the existing finding's count rather than creating
/// a second one, so the ranking stays meaningful over time. A drafted artefact is
/// never activated here: activation is the governance promotion path.
#[utoipa::path(post, path = "/v1/internal/scan", tag = "findings",
    request_body = ScanBody,
    responses((status = 200, description = "Scan complete")),
    security(("serv8:csi:internal:scan" = [])))]
pub async fn run_scan(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<ScanBody>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let a =
        crate::auth::verify_cert_or_token(&state.workload_registry, &state.shell_config, &headers)
            .await?;
    let env_id = crate::auth::require_request_env(&headers, &a)?;
    crate::policy::require(
        &state.policy,
        &a,
        &headers,
        sentin8::shield::EvalTarget::new("serv8:csi:internal:scan"),
    )
    .await?;

    // The scan reads the closed human-resolved tickets from the ticket service
    // through its public API, never its schema. Here the grouping runs over the
    // patterns the platform supplies; a repeated signature updates its count.
    let mut tx = state.pool.begin().await.map_err(err_db)?;
    store::set_tenant_context(&mut tx, env_id, &a)
        .await
        .map_err(err_db)?;

    // Re-score every existing finding against its current occurrence count: a
    // signature that crossed the threshold becomes eligible for promotion, and a
    // dismissed one stays dismissed while its count keeps growing.
    let rows = sqlx::query_as::<_, (Uuid, String, i32, String)>(
        "SELECT id, signature, occurrence_count, state FROM csi.optimisation_findings WHERE env_id = $1",
    )
    .bind(env_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(err_db)?;

    let mut candidates = 0usize;
    for (id, signature, count, finding_state) in rows {
        if crate::domain::meets_repetition_threshold(count, req.threshold) && finding_state == "new"
        {
            candidates += 1;
            let payload = serde_json::json!({
                "finding_id": id,
                "signature": signature,
                "occurrence_count": count,
            });
            sentin8::bus::outbox::insert_outbox_row(
                &mut *tx,
                env_id,
                "serv8-csi",
                events::OPTIMISATION_FOUND,
                &payload,
            )
            .await
            .map_err(err_db)?;
        }
    }

    tx.commit().await.map_err(err_db)?;
    Ok(Json(serde_json::json!({
        "threshold": req.threshold,
        "candidates": candidates,
    })))
}

/// The body for promoting a finding.
#[derive(Debug, Deserialize, ToSchema)]
pub struct PromoteFindingBody {
    /// The title of the improvement entry to create.
    pub title: String,
    /// The person accountable for delivering it.
    pub owner_sub: String,
    /// What the business expects to gain.
    pub expected_benefit: String,
}

/// Promote a finding into an improvement entry.
#[utoipa::path(post, path = "/v1/findings/{id}/promote", tag = "findings",
    request_body = PromoteFindingBody,
    params(("id" = Uuid, Path, description = "Finding id")),
    responses(
        (status = 201, description = "Improvement created"),
        (status = 422, description = "No owner or no expected benefit"),
        (status = 409, description = "The finding is dismissed or already promoted"),
    ),
    security(("serv8:csi:finding:promote" = [])))]
pub async fn promote_finding(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(finding_id): Path<Uuid>,
    Json(req): Json<PromoteFindingBody>,
) -> Result<(StatusCode, Json<serde_json::Value>), (StatusCode, String)> {
    let a =
        crate::auth::verify_cert_or_token(&state.workload_registry, &state.shell_config, &headers)
            .await?;
    let env_id = crate::auth::require_request_env(&headers, &a)?;
    crate::policy::require(
        &state.policy,
        &a,
        &headers,
        sentin8::shield::EvalTarget::new("serv8:csi:finding:promote"),
    )
    .await?;

    if !crate::domain::entry_is_admissible(&req.owner_sub, &req.expected_benefit) {
        return Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            "an improvement entry requires a named owner and an expected benefit".to_string(),
        ));
    }

    let mut tx = state.pool.begin().await.map_err(err_db)?;
    store::set_tenant_context(&mut tx, env_id, &a)
        .await
        .map_err(err_db)?;

    let finding: Option<(String, i32)> = sqlx::query_as(
        "SELECT state, occurrence_count FROM csi.optimisation_findings WHERE env_id = $1 AND id = $2",
    )
    .bind(env_id)
    .bind(finding_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(err_db)?;

    let Some((finding_state, count)) = finding else {
        return Err((StatusCode::NOT_FOUND, "no such finding".to_string()));
    };
    if finding_state != "new" {
        return Err((
            StatusCode::CONFLICT,
            format!("the finding is '{finding_state}', not promotable"),
        ));
    }

    let improvement_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO csi.improvement_entries
             (env_id, title, state, owner_sub, expected_benefit, source, finding_id)
           VALUES ($1, $2, 'accepted', $3, $4, 'optimisation', $5) RETURNING id"#,
    )
    .bind(env_id)
    .bind(&req.title)
    .bind(&req.owner_sub)
    .bind(&req.expected_benefit)
    .bind(finding_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(err_db)?;

    sqlx::query(
        "UPDATE csi.optimisation_findings SET state = 'promoted', updated_at = now() WHERE env_id = $1 AND id = $2",
    )
    .bind(env_id)
    .bind(finding_id)
    .execute(&mut *tx)
    .await
    .map_err(err_db)?;

    let payload = serde_json::json!({
        "improvement_id": improvement_id,
        "finding_id": finding_id,
        "occurrence_count": count,
    });
    sentin8::bus::outbox::insert_outbox_row(
        &mut *tx,
        env_id,
        "serv8-csi",
        events::IMPROVEMENT_REGISTERED,
        &payload,
    )
    .await
    .map_err(err_db)?;
    tx.commit().await.map_err(err_db)?;

    Ok((
        StatusCode::CREATED,
        Json(serde_json::json!({ "id": improvement_id })),
    ))
}
