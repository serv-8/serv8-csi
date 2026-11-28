// SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
// SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
// SPDX-FileCopyrightText: Copyright Contributors to the Serv8:CSI
// SPDX-License-Identifier: Apache-2.0

//! OpenAPI document for Serv8:CSI.

use utoipa::OpenApi;

/// The assembled OpenAPI document.
#[derive(OpenApi)]
#[openapi(
    info(
        title = "Serv8:CSI",
        description = "The improvement register that refuses orphan ideas, and the weekly optimisation scan that produces findings rather than silent automation.",
        license(name = "Apache-2.0")
    ),
    paths(
        crate::handlers::health,
        crate::status::operational_status,
        crate::admin::render_page,
        crate::handlers::list_improvements,
        crate::handlers::create_improvement,
        crate::handlers::complete_improvement,
        crate::handlers::list_findings,
        crate::handlers::promote_finding,
        crate::handlers::run_scan,
    ),
    components(schemas(
        crate::status::OperationalStatus,
        crate::handlers::ImprovementView,
        crate::handlers::CreateImprovementBody,
        crate::handlers::CompleteImprovementBody,
        crate::handlers::PromoteFindingBody,
        crate::handlers::ScanBody,
    )),
    tags(
        (name = "health", description = "Liveness"),
        (name = "status", description = "Operational lags"),
        (name = "improvements", description = "The improvement register"),
        (name = "findings", description = "Optimisation findings"),
    )
)]
pub struct CSIOpenApi;

/// Serialize the OpenAPI document for the registration dump.
///
/// Returns `Value::Null` rather than panicking: this runs inside the CLI's
/// `--print-registration` path, where a panic would surface as an opaque
/// process crash instead of a diagnosable error.
pub fn dump() -> serde_json::Value {
    use utoipa::OpenApi as _;
    serde_json::to_value(CSIOpenApi::openapi()).unwrap_or(serde_json::Value::Null)
}
