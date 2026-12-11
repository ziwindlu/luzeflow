use axum::extract::{rejection::JsonRejection, State};
use axum::http::StatusCode;
use axum::routing::get;
use axum::{Json, Router};
use serde::Deserialize;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::gateway::{Settings as GatewaySettings, View as GatewayView};
use crate::state::{validate_inspect, AppState, ConfigView, InspectSettings};
use crate::{ControlPlaneError, KERNEL_PRODUCT_NAME};

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(get_health))
        .route("/version", get(get_version))
        .route("/config", get(get_config).put(put_config))
        .route("/inspect", get(get_inspect).put(put_inspect))
        .route("/gateway", get(get_gateway).put(put_gateway))
        .with_state(state)
}

pub(crate) fn read_router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(get_health))
        .route("/version", get(get_version))
        .route("/config", get(get_config))
        .route("/inspect", get(get_inspect))
        .with_state(state)
}

#[derive(Serialize)]
struct HealthStatus {
    status: &'static str,
}

#[derive(Serialize)]
struct VersionInfo {
    luzeflow: &'static str,
    kernel: &'static str,
}

#[derive(Serialize)]
struct ErrorBody {
    message: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfigUpdate {
    overlay: Value,
}

type ApiError = (StatusCode, Json<ErrorBody>);

async fn get_health() -> Json<HealthStatus> {
    Json(HealthStatus { status: "ok" })
}

async fn get_version() -> Json<VersionInfo> {
    Json(VersionInfo {
        luzeflow: env!("CARGO_PKG_VERSION"),
        kernel: KERNEL_PRODUCT_NAME,
    })
}

async fn get_config(State(state): State<AppState>) -> Result<Json<ConfigView>, ApiError> {
    state.config_view().map(Json).map_err(to_api_error)
}

async fn put_config(
    State(state): State<AppState>,
    payload: Result<Json<ConfigUpdate>, JsonRejection>,
) -> Result<Json<ConfigView>, ApiError> {
    let Json(update) = payload.map_err(|_| invalid("invalid_overlay"))?;
    let overlay = overlay_object(update.overlay)?;
    state
        .replace_overlay(overlay)
        .map(Json)
        .map_err(|err| match err {
            ControlPlaneError::Storage(message) if message == "invalid_overlay" => invalid(message),
            other => to_api_error(other),
        })
}

async fn get_inspect(State(state): State<AppState>) -> Result<Json<InspectSettings>, ApiError> {
    state.inspect_settings().map(Json).map_err(to_api_error)
}

async fn put_inspect(
    State(state): State<AppState>,
    payload: Result<Json<InspectSettings>, JsonRejection>,
) -> Result<Json<InspectSettings>, ApiError> {
    let Json(settings) = payload.map_err(|err| invalid(err.body_text()))?;
    validate_inspect(&settings).map_err(to_api_error)?;
    state.put_inspect(settings).map(Json).map_err(to_api_error)
}

async fn get_gateway(State(state): State<AppState>) -> Result<Json<GatewayView>, ApiError> {
    state
        .gateway_settings()
        .map(|settings| Json(GatewayView::unavailable(settings)))
        .map_err(to_api_error)
}

async fn put_gateway(
    State(state): State<AppState>,
    payload: Result<Json<GatewaySettings>, JsonRejection>,
) -> Result<Json<GatewayView>, ApiError> {
    let Json(settings) = payload.map_err(|_| invalid("网关配置格式无效。"))?;
    settings.validate().map_err(invalid)?;
    if settings.enabled {
        return Err((
            StatusCode::SERVICE_UNAVAILABLE,
            Json(ErrorBody {
                message: "请在桌面会话中启用网关。".into(),
            }),
        ));
    }
    state
        .put_gateway(settings)
        .map(|settings| Json(GatewayView::unavailable(settings)))
        .map_err(to_api_error)
}

fn overlay_object(value: Value) -> Result<Map<String, Value>, ApiError> {
    match value {
        Value::Object(map) => Ok(map),
        _ => Err(invalid("invalid_overlay")),
    }
}

fn invalid(message: impl Into<String>) -> ApiError {
    (
        StatusCode::BAD_REQUEST,
        Json(ErrorBody {
            message: message.into(),
        }),
    )
}

fn conflict(message: impl Into<String>) -> ApiError {
    (
        StatusCode::CONFLICT,
        Json(ErrorBody {
            message: message.into(),
        }),
    )
}

fn to_api_error(err: ControlPlaneError) -> ApiError {
    match err {
        ControlPlaneError::Storage(message) if message == "invalid_overlay" => invalid(message),
        ControlPlaneError::Storage(message)
            if message == "interface_required"
                || message == "subnet_unsupported"
                || message == "wildcard_host" =>
        {
            invalid(message)
        }
        ControlPlaneError::Storage(message) if message.contains("listenPort") => invalid(message),
        ControlPlaneError::Conflict(message) => conflict(message),
        other => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorBody {
                message: other.to_string(),
            }),
        ),
    }
}
