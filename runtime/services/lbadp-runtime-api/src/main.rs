use std::{convert::Infallible, env, net::SocketAddr, time::Duration};

use adp_contracts::{
    AppendMessageRequest, CreateSessionRequest, GatewayRequest, GatewayResponse, Message,
    MessageType, Run, RunEvent, RunStatus, Session, ToolInvocationRecord, ToolInvocationRequest,
    ToolSpec,
};
use async_nats::Client as NatsClient;
use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse,
    },
    routing::{get, post},
    Json, Router,
};
use chrono::{DateTime, Utc};
use reqwest::Client as HttpClient;
use sqlx::{postgres::PgPoolOptions, PgPool, Row};
use tokio::sync::mpsc;
use tokio_stream::{wrappers::ReceiverStream, StreamExt};
use tower_http::trace::TraceLayer;
use tracing::{error, info, warn};
use uuid::Uuid;

const SUPPORT_APP_PUBLIC_ID: &str = "miniapp";
const SUPPORT_ASSISTANT_PUBLIC_ID: &str = "customer-support";
const SUPPORT_ACTIVE_STATUS: &str = "active";
const SUPPORT_CLOSED_STATUS: &str = "closed";

#[derive(Clone)]
struct AppState {
    pool: PgPool,
    nats_client: NatsClient,
    run_events_subject: String,
    http_client: HttpClient,
    model_gateway_url: String,
    tool_executor_url: String,
}

#[derive(serde::Deserialize)]
struct SupportSessionRequest {
    user_ref: String,
    trace_id: String,
    channel: String,
}

#[derive(serde::Serialize)]
struct SupportSessionResponse {
    session_id: String,
    app_id: String,
    assistant_id: String,
}

#[derive(serde::Serialize)]
struct SupportHistoryResponse {
    messages: Vec<SupportHistoryMessage>,
}

#[derive(serde::Serialize)]
struct SupportHistoryMessage {
    id: String,
    role: String,
    #[serde(rename = "type")]
    message_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    choices: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    widget_payload: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    retryable: Option<bool>,
    created_at: DateTime<Utc>,
}

#[derive(serde::Deserialize)]
struct SupportChatRequest {
    session_id: String,
    message: String,
    trace_id: String,
}

#[derive(Clone)]
struct SupportSessionRow {
    id: String,
    user_ref: String,
    channel: String,
    trace_id: String,
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter("lbadp_runtime_api=debug,tower_http=info")
        .init();

    let database_url = env::var("RUNTIME_DATABASE_URL")
        .unwrap_or_else(|_| "postgres://lebitadp:lebitadp@localhost:5432/lebitadp".to_string());
    let nats_url = env::var("NATS_URL").unwrap_or_else(|_| "nats://localhost:4222".to_string());
    let run_events_subject = env::var("LBADP_NATS_SUBJECT_RUN_EVENTS")
        .unwrap_or_else(|_| "lbadp.run_events".to_string());
    let model_gateway_url =
        env::var("LBADP_MODEL_GATEWAY_URL").unwrap_or_else(|_| "http://127.0.0.1:8082".to_string());
    let tool_executor_url =
        env::var("LBADP_TOOL_EXECUTOR_URL").unwrap_or_else(|_| "http://127.0.0.1:8083".to_string());
    let addr = env::var("RUNTIME_API_LISTEN_ADDR").unwrap_or_else(|_| "127.0.0.1:8081".to_string());

    let pool = PgPoolOptions::new()
        .max_connections(10)
        .connect(&database_url)
        .await
        .expect("runtime database connection");
    let nats_client = async_nats::connect(&nats_url)
        .await
        .expect("nats connection");

    let state = AppState {
        pool,
        nats_client,
        run_events_subject,
        http_client: HttpClient::new(),
        model_gateway_url,
        tool_executor_url,
    };

    let app = Router::new()
        .route("/healthz", get(health))
        .route("/v1/sessions", post(create_session))
        .route(
            "/v1/sessions/{id}/messages",
            post(append_message).get(list_messages),
        )
        .route("/v1/runs/{id}", get(get_run))
        .route(
            "/api/v1/support/session",
            post(create_or_get_support_session),
        )
        .route(
            "/api/v1/support/session/{session_id}/history",
            get(get_support_history),
        )
        .route("/api/v1/support/chat/stream", post(stream_support_chat))
        .route(
            "/api/v1/support/session/{session_id}/close",
            post(close_support_session),
        )
        .with_state(state)
        .layer(TraceLayer::new_for_http());

    let addr: SocketAddr = addr.parse().expect("valid runtime address");
    info!(%addr, "runtime api listening");
    let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}

async fn health() -> impl IntoResponse {
    Json(serde_json::json!({ "status": "ok", "service": "lbadp-runtime-api" }))
}

async fn create_or_get_support_session(
    State(state): State<AppState>,
    Json(payload): Json<SupportSessionRequest>,
) -> impl IntoResponse {
    match find_active_support_session(&state.pool, &payload.user_ref, &payload.channel).await {
        Ok(Some(session)) => (
            StatusCode::OK,
            Json(SupportSessionResponse {
                session_id: session.id,
                app_id: SUPPORT_APP_PUBLIC_ID.to_string(),
                assistant_id: SUPPORT_ASSISTANT_PUBLIC_ID.to_string(),
            }),
        )
            .into_response(),
        Ok(None) => {
            let session_id = format!("session_{}", Uuid::new_v4());
            let created_at = Utc::now();
            let result = sqlx::query(
                r#"
                insert into sessions (id, tenant, app, assistant, user_ref, session_ref, channel, trace_id, status, created_at)
                values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
                "#,
            )
            .bind(&session_id)
            .bind("support")
            .bind(SUPPORT_APP_PUBLIC_ID)
            .bind(SUPPORT_ASSISTANT_PUBLIC_ID)
            .bind(&payload.user_ref)
            .bind(&session_id)
            .bind(&payload.channel)
            .bind(&payload.trace_id)
            .bind(SUPPORT_ACTIVE_STATUS)
            .bind(created_at)
            .execute(&state.pool)
            .await;

            match result {
                Ok(_) => (
                    StatusCode::CREATED,
                    Json(SupportSessionResponse {
                        session_id,
                        app_id: SUPPORT_APP_PUBLIC_ID.to_string(),
                        assistant_id: SUPPORT_ASSISTANT_PUBLIC_ID.to_string(),
                    }),
                )
                    .into_response(),
                Err(err) => {
                    error!(?err, "failed to create support session");
                    (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(serde_json::json!({ "error": "failed to create support session" })),
                    )
                        .into_response()
                }
            }
        }
        Err(err) => {
            error!(?err, "failed to query support session");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": "failed to query support session" })),
            )
                .into_response()
        }
    }
}

async fn get_support_history(
    Path(session_id): Path<String>,
    State(state): State<AppState>,
) -> impl IntoResponse {
    let query = sqlx::query(
        r#"
        select id, role, message_type, text, payload_json, created_at
        from messages
        where session_id = $1
        order by created_at asc
        limit 100
        "#,
    )
    .bind(session_id);

    match query.fetch_all(&state.pool).await {
        Ok(rows) => {
            let messages = rows
                .into_iter()
                .filter_map(|row| map_history_message(row))
                .collect::<Vec<_>>();
            (StatusCode::OK, Json(SupportHistoryResponse { messages })).into_response()
        }
        Err(err) => {
            error!(?err, "failed to fetch support history");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": "failed to fetch support history" })),
            )
                .into_response()
        }
    }
}

async fn stream_support_chat(
    State(state): State<AppState>,
    Json(payload): Json<SupportChatRequest>,
) -> impl IntoResponse {
    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(16);
    let state_clone = state.clone();
    tokio::spawn(async move {
        run_support_stream(state_clone, payload, tx).await;
    });

    Sse::new(ReceiverStream::new(rx)).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(15))
            .text("keep-alive"),
    )
}

async fn close_support_session(
    Path(session_id): Path<String>,
    State(state): State<AppState>,
) -> impl IntoResponse {
    let closed_at = Utc::now();
    let result = sqlx::query("update sessions set status = $1 where id = $2")
        .bind(SUPPORT_CLOSED_STATUS)
        .bind(&session_id)
        .execute(&state.pool)
        .await;

    match result {
        Ok(_) => {
            let event = RunEvent {
                id: format!("event_{}", Uuid::new_v4()),
                event_type: "session.closed".to_string(),
                tenant: "support".to_string(),
                app: SUPPORT_APP_PUBLIC_ID.to_string(),
                assistant: SUPPORT_ASSISTANT_PUBLIC_ID.to_string(),
                session_id: session_id.clone(),
                run_id: String::new(),
                trace_id: format!("trace_close_{}", session_id),
                payload: serde_json::json!({ "closed_at": closed_at }),
                created_at: closed_at,
            };
            publish_run_event(&state, &event).await;
            (
                StatusCode::OK,
                Json(serde_json::json!({ "session_id": session_id, "status": "closed" })),
            )
                .into_response()
        }
        Err(err) => {
            error!(?err, "failed to close support session");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": "failed to close support session" })),
            )
                .into_response()
        }
    }
}

async fn create_session(
    State(state): State<AppState>,
    Json(payload): Json<CreateSessionRequest>,
) -> impl IntoResponse {
    let session = Session {
        id: format!("session_{}", Uuid::new_v4()),
        tenant: payload.tenant,
        app: payload.app,
        assistant: payload.assistant,
        user_ref: payload.user_ref,
        session_ref: payload.session_ref,
        channel: payload.channel,
        trace_id: payload.trace_id,
        status: RunStatus::Queued,
        created_at: Utc::now(),
    };

    let query = sqlx::query(
        r#"
        insert into sessions (id, tenant, app, assistant, user_ref, session_ref, channel, trace_id, status, created_at)
        values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
        "#,
    )
    .bind(&session.id)
    .bind(&session.tenant)
    .bind(&session.app)
    .bind(&session.assistant)
    .bind(&session.user_ref)
    .bind(&session.session_ref)
    .bind(&session.channel)
    .bind(&session.trace_id)
    .bind(run_status_value(session.status))
    .bind(session.created_at);

    if let Err(err) = query.execute(&state.pool).await {
        error!(?err, "failed to create session");
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": "failed to create session" })),
        )
            .into_response();
    }

    (StatusCode::CREATED, Json(session)).into_response()
}

async fn append_message(
    Path(session_id): Path<String>,
    State(state): State<AppState>,
    Json(payload): Json<AppendMessageRequest>,
) -> impl IntoResponse {
    let session = match fetch_session(&state.pool, &session_id).await {
        Ok(Some(session)) => session,
        Ok(None) => {
            return (
                StatusCode::NOT_FOUND,
                Json(serde_json::json!({ "error": "session not found" })),
            )
                .into_response()
        }
        Err(err) => {
            error!(?err, "failed to load session");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": "failed to load session" })),
            )
                .into_response();
        }
    };

    let run = Run {
        id: format!("run_{}", Uuid::new_v4()),
        session_id: session_id.clone(),
        status: RunStatus::Running,
        trace_id: payload.trace_id.clone(),
        current_step: "lbadp-model-gateway".to_string(),
        error_code: None,
        error_message: None,
        started_at: Utc::now(),
        finished_at: None,
    };

    let user_message = Message {
        id: format!("msg_{}", Uuid::new_v4()),
        session_id: session_id.clone(),
        run_id: run.id.clone(),
        role: "user".to_string(),
        message_type: MessageType::Text,
        text: payload.message.clone(),
        payload: payload.context_delta.clone(),
        created_at: Utc::now(),
    };
    let progress_message = Message {
        id: format!("msg_{}", Uuid::new_v4()),
        session_id: session_id.clone(),
        run_id: run.id.clone(),
        role: "assistant".to_string(),
        message_type: MessageType::Progress,
        text: "Run accepted and queued for execution".to_string(),
        payload: serde_json::json!({ "step": "lbadp-model-gateway" }),
        created_at: Utc::now(),
    };
    let event = RunEvent {
        id: format!("event_{}", Uuid::new_v4()),
        event_type: "run.started".to_string(),
        tenant: session.tenant.clone(),
        app: session.app.clone(),
        assistant: session.assistant.clone(),
        session_id: session_id.clone(),
        run_id: run.id.clone(),
        trace_id: run.trace_id.clone(),
        payload: serde_json::json!({
            "current_step": run.current_step,
            "message_id": progress_message.id,
        }),
        created_at: Utc::now(),
    };

    let mut tx = match state.pool.begin().await {
        Ok(tx) => tx,
        Err(err) => {
            error!(?err, "failed to start runtime transaction");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": "failed to start transaction" })),
            )
                .into_response();
        }
    };

    let result = async {
        sqlx::query("update sessions set status = $1 where id = $2")
            .bind(run_status_value(RunStatus::Running))
            .bind(&session_id)
            .execute(&mut *tx)
            .await?;

        sqlx::query(
            r#"
            insert into runs (id, session_id, status, trace_id, current_step, error_code, error_message, started_at, finished_at)
            values ($1, $2, $3, $4, $5, $6, $7, $8, $9)
            "#,
        )
        .bind(&run.id)
        .bind(&run.session_id)
        .bind(run_status_value(run.status))
        .bind(&run.trace_id)
        .bind(&run.current_step)
        .bind(run.error_code.as_deref())
        .bind(run.error_message.as_deref())
        .bind(run.started_at)
        .bind(run.finished_at)
        .execute(&mut *tx)
        .await?;

        insert_message(&mut tx, &user_message).await?;
        insert_message(&mut tx, &progress_message).await?;
        insert_run_event(&mut tx, &event).await?;

        Ok::<(), sqlx::Error>(())
    }
    .await;

    if let Err(err) = result {
        let _ = tx.rollback().await;
        error!(?err, "failed to append message");
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": "failed to append message" })),
        )
            .into_response();
    }

    if let Err(err) = tx.commit().await {
        error!(?err, "failed to commit runtime transaction");
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": "failed to commit message" })),
        )
            .into_response();
    }

    publish_run_event(&state, &event).await;

    let execution_state = state.clone();
    let execution_run = run.clone();
    let execution_session = session.clone();
    let execution_prompt = payload.message.clone();
    tokio::spawn(async move {
        execute_run(
            execution_state,
            execution_session,
            execution_run,
            execution_prompt,
        )
        .await;
    });

    (StatusCode::ACCEPTED, Json(run)).into_response()
}

async fn get_run(Path(id): Path<String>, State(state): State<AppState>) -> impl IntoResponse {
    let query = sqlx::query(
        r#"
        select id, session_id, status, trace_id, current_step, error_code, error_message, started_at, finished_at
        from runs where id = $1
        "#,
    )
    .bind(id);

    match query.fetch_optional(&state.pool).await {
        Ok(Some(row)) => {
            let run = Run {
                id: row.get("id"),
                session_id: row.get("session_id"),
                status: parse_run_status(row.get::<String, _>("status")),
                trace_id: row.get("trace_id"),
                current_step: row.get("current_step"),
                error_code: row.get("error_code"),
                error_message: row.get("error_message"),
                started_at: row.get("started_at"),
                finished_at: row.get("finished_at"),
            };
            (StatusCode::OK, Json(run)).into_response()
        }
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "run not found" })),
        )
            .into_response(),
        Err(err) => {
            error!(?err, "failed to query run");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": "failed to query run" })),
            )
                .into_response()
        }
    }
}

async fn list_messages(
    Path(session_id): Path<String>,
    State(state): State<AppState>,
) -> impl IntoResponse {
    let query = sqlx::query(
        r#"
        select id, session_id, run_id, role, message_type, text, payload_json, created_at
        from messages
        where session_id = $1
        order by created_at asc
        "#,
    )
    .bind(session_id);

    match query.fetch_all(&state.pool).await {
        Ok(rows) => {
            let items = rows
                .into_iter()
                .map(|row| Message {
                    id: row.get("id"),
                    session_id: row.get("session_id"),
                    run_id: row.get("run_id"),
                    role: row.get("role"),
                    message_type: parse_message_type(row.get::<String, _>("message_type")),
                    text: row.get("text"),
                    payload: row
                        .get::<sqlx::types::Json<serde_json::Value>, _>("payload_json")
                        .0,
                    created_at: row.get("created_at"),
                })
                .collect::<Vec<_>>();
            (StatusCode::OK, Json(serde_json::json!({ "items": items }))).into_response()
        }
        Err(err) => {
            error!(?err, "failed to query messages");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": "failed to query messages" })),
            )
                .into_response()
        }
    }
}

async fn find_active_support_session(
    pool: &PgPool,
    user_ref: &str,
    channel: &str,
) -> Result<Option<SupportSessionRow>, sqlx::Error> {
    let row = sqlx::query(
        r#"
        select id, user_ref, channel, trace_id
        from sessions
        where app = $1
          and assistant = $2
          and user_ref = $3
          and channel = $4
          and status <> $5
        order by created_at desc
        limit 1
        "#,
    )
    .bind(SUPPORT_APP_PUBLIC_ID)
    .bind(SUPPORT_ASSISTANT_PUBLIC_ID)
    .bind(user_ref)
    .bind(channel)
    .bind(SUPPORT_CLOSED_STATUS)
    .fetch_optional(pool)
    .await?;

    Ok(row.map(|row| SupportSessionRow {
        id: row.get("id"),
        user_ref: row.get("user_ref"),
        channel: row.get("channel"),
        trace_id: row.get("trace_id"),
    }))
}

fn map_history_message(row: sqlx::postgres::PgRow) -> Option<SupportHistoryMessage> {
    let message_type = row.get::<String, _>("message_type");
    let payload = row
        .get::<sqlx::types::Json<serde_json::Value>, _>("payload_json")
        .0;
    let created_at = row.get("created_at");
    let id = row.get("id");
    let role = row.get("role");
    let text: String = row.get("text");

    let rich_kind = payload
        .get("message_type")
        .and_then(|value| value.as_str())
        .unwrap_or("");

    match (message_type.as_str(), rich_kind) {
        ("rich_content", "choice") => Some(SupportHistoryMessage {
            id,
            role,
            message_type: "choice".to_string(),
            text: None,
            message: payload
                .get("message")
                .and_then(|value| value.as_str())
                .map(str::to_string),
            choices: payload.get("choices").and_then(|value| {
                value.as_array().map(|items| {
                    items
                        .iter()
                        .filter_map(|item| item.as_str().map(str::to_string))
                        .collect::<Vec<_>>()
                })
            }),
            widget_payload: None,
            reason: None,
            retryable: None,
            created_at,
        }),
        ("text", _) => Some(SupportHistoryMessage {
            id,
            role,
            message_type,
            text: Some(text),
            message: None,
            choices: None,
            widget_payload: None,
            reason: None,
            retryable: None,
            created_at,
        }),
        ("choice", _) => Some(SupportHistoryMessage {
            id,
            role,
            message_type,
            text: None,
            message: payload
                .get("message")
                .and_then(|value| value.as_str())
                .map(str::to_string),
            choices: payload.get("choices").and_then(|value| {
                value.as_array().map(|items| {
                    items
                        .iter()
                        .filter_map(|item| item.as_str().map(str::to_string))
                        .collect::<Vec<_>>()
                })
            }),
            widget_payload: None,
            reason: None,
            retryable: None,
            created_at,
        }),
        ("widget", _) => Some(SupportHistoryMessage {
            id,
            role,
            message_type,
            text: None,
            message: None,
            choices: None,
            widget_payload: Some(payload),
            reason: None,
            retryable: None,
            created_at,
        }),
        ("handoff_notice", _) => Some(SupportHistoryMessage {
            id,
            role,
            message_type: "handoff".to_string(),
            text: None,
            message: payload
                .get("message")
                .and_then(|value| value.as_str())
                .map(str::to_string)
                .or(Some(text)),
            choices: None,
            widget_payload: None,
            reason: payload
                .get("reason")
                .and_then(|value| value.as_str())
                .map(str::to_string),
            retryable: None,
            created_at,
        }),
        ("error", _) => Some(SupportHistoryMessage {
            id,
            role,
            message_type,
            text: None,
            message: payload
                .get("message")
                .and_then(|value| value.as_str())
                .map(str::to_string)
                .or(Some(text)),
            choices: None,
            widget_payload: None,
            reason: None,
            retryable: payload.get("retryable").and_then(|value| value.as_bool()),
            created_at,
        }),
        _ => None,
    }
}

async fn run_support_stream(
    state: AppState,
    payload: SupportChatRequest,
    tx: mpsc::Sender<Result<Event, Infallible>>,
) {
    let Some(session) = (match fetch_session(&state.pool, &payload.session_id).await {
        Ok(session) => session,
        Err(err) => {
            let _ = send_support_error(
                &tx,
                "客服暂时不可用",
                true,
                Some(format!("load session failed: {err}")),
            )
            .await;
            return;
        }
    }) else {
        let _ = send_support_error(&tx, "session_not_found", false, None).await;
        return;
    };

    let run = match create_support_run(&state.pool, &session, &payload).await {
        Ok(run) => run,
        Err(err) => {
            let _ = send_support_error(&tx, "invalid_request", false, Some(err)).await;
            return;
        }
    };

    let session_event = Event::default().event("session").data(
        serde_json::json!({
            "session_id": session.id,
            "external_session_id": session.id,
            "run_id": run.id,
            "status": "active",
        })
        .to_string(),
    );
    let _ = tx.send(Ok(session_event)).await;

    if let Some(choice_event) = support_choice_event(&session, &run, &payload.message) {
        let _ = persist_support_message(&state.pool, &choice_event.0).await;
        let _ = tx.send(Ok(choice_event.1)).await;
        let _ = send_done(&tx, &session.id, &run.id).await;
        let _ = mark_run_completed(&state.pool, &run.id).await;
        return;
    }

    if is_handoff_prompt(&payload.message) {
        let handoff_message = Message {
            id: format!("msg_{}", Uuid::new_v4()),
            session_id: session.id.clone(),
            run_id: run.id.clone(),
            role: "assistant".to_string(),
            message_type: MessageType::HandoffNotice,
            text: "这类问题我先为你转人工处理。".to_string(),
            payload: serde_json::json!({
                "reason": "refund_or_complaint",
                "message": "这类问题我先为你转人工处理。"
            }),
            created_at: Utc::now(),
        };
        let _ = persist_support_message(&state.pool, &handoff_message).await;
        let handoff_event = Event::default().event("message").data(
            serde_json::json!({
                "type": "handoff",
                "reason": "refund_or_complaint",
                "message": "这类问题我先为你转人工处理。"
            })
            .to_string(),
        );
        let _ = tx.send(Ok(handoff_event)).await;
        let webhook_event = RunEvent {
            id: format!("event_{}", Uuid::new_v4()),
            event_type: "handoff.requested".to_string(),
            tenant: session.tenant.clone(),
            app: session.app.clone(),
            assistant: session.assistant.clone(),
            session_id: session.id.clone(),
            run_id: run.id.clone(),
            trace_id: run.trace_id.clone(),
            payload: serde_json::json!({
                "reason": "refund_or_complaint",
                "message": "这类问题我先为你转人工处理。"
            }),
            created_at: Utc::now(),
        };
        publish_run_event(&state, &webhook_event).await;
        let _ = send_done(&tx, &session.id, &run.id).await;
        let _ = mark_run_completed(&state.pool, &run.id).await;
        return;
    }

    let tool_specs = support_tool_specs();
    let model_response =
        match call_model_gateway(&state, &run.trace_id, &payload.message, &tool_specs).await {
            Ok(response) => response,
            Err(err) => {
                let _ =
                    send_support_error(&tx, "upstream_unavailable", true, Some(err.clone())).await;
                fail_run(&state, &run, "upstream_unavailable", &err).await;
                return;
            }
        };

    let tool_outputs = if model_response.tool_calls.is_empty() {
        Vec::new()
    } else {
        match execute_support_tools(&state, &run, &tool_specs, model_response.tool_calls).await {
            Ok(outputs) => outputs,
            Err(err) => {
                let _ = send_support_error(&tx, "tool_failed", false, Some(err.clone())).await;
                fail_run(&state, &run, "tool_failed", &err).await;
                return;
            }
        }
    };

    if let Some(widget_event) = support_widget_event(&session, &run, &tool_outputs) {
        let _ = persist_support_message(&state.pool, &widget_event.0).await;
        let _ = tx.send(Ok(widget_event.1)).await;
    }

    let final_message_text = if tool_outputs.is_empty() {
        model_response.text
    } else {
        let followup_prompt = format!(
            "{}\n\nTool outputs:\n{}",
            payload.message,
            serde_json::to_string_pretty(&tool_outputs).unwrap_or_default()
        );
        match call_model_gateway(&state, &run.trace_id, &followup_prompt, &[]).await {
            Ok(response) => response.text,
            Err(err) => format!("fallback response (upstream_unavailable): {err}"),
        }
    };

    let final_message = Message {
        id: format!("msg_{}", Uuid::new_v4()),
        session_id: session.id.clone(),
        run_id: run.id.clone(),
        role: "assistant".to_string(),
        message_type: MessageType::Text,
        text: final_message_text.clone(),
        payload: serde_json::json!({}),
        created_at: Utc::now(),
    };
    let _ = persist_support_message(&state.pool, &final_message).await;
    let _ = tx
        .send(Ok(Event::default().event("message").data(
            serde_json::json!({ "type": "text", "text": final_message_text }).to_string(),
        )))
        .await;

    let complete_event = RunEvent {
        id: format!("event_{}", Uuid::new_v4()),
        event_type: "run.completed".to_string(),
        tenant: session.tenant.clone(),
        app: session.app.clone(),
        assistant: session.assistant.clone(),
        session_id: session.id.clone(),
        run_id: run.id.clone(),
        trace_id: run.trace_id.clone(),
        payload: serde_json::json!({ "message_id": final_message.id }),
        created_at: Utc::now(),
    };
    publish_run_event(&state, &complete_event).await;
    let _ = mark_run_completed(&state.pool, &run.id).await;
    let _ = send_done(&tx, &session.id, &run.id).await;
}

async fn create_support_run(
    pool: &PgPool,
    session: &Session,
    payload: &SupportChatRequest,
) -> Result<Run, String> {
    let run = Run {
        id: format!("run_{}", Uuid::new_v4()),
        session_id: session.id.clone(),
        status: RunStatus::Running,
        trace_id: payload.trace_id.clone(),
        current_step: "support_stream".to_string(),
        error_code: None,
        error_message: None,
        started_at: Utc::now(),
        finished_at: None,
    };
    let user_message = Message {
        id: format!("msg_{}", Uuid::new_v4()),
        session_id: session.id.clone(),
        run_id: run.id.clone(),
        role: "user".to_string(),
        message_type: MessageType::Text,
        text: payload.message.clone(),
        payload: serde_json::json!({}),
        created_at: Utc::now(),
    };

    let mut tx = pool.begin().await.map_err(|err| err.to_string())?;
    sqlx::query("update sessions set status = $1 where id = $2")
        .bind(SUPPORT_ACTIVE_STATUS)
        .bind(&session.id)
        .execute(&mut *tx)
        .await
        .map_err(|err| err.to_string())?;
    sqlx::query(
        "insert into runs (id, session_id, status, trace_id, current_step, error_code, error_message, started_at, finished_at) values ($1,$2,$3,$4,$5,$6,$7,$8,$9)",
    )
    .bind(&run.id)
    .bind(&run.session_id)
    .bind(run_status_value(run.status))
    .bind(&run.trace_id)
    .bind(&run.current_step)
    .bind(run.error_code.as_deref())
    .bind(run.error_message.as_deref())
    .bind(run.started_at)
    .bind(run.finished_at)
    .execute(&mut *tx)
    .await
    .map_err(|err| err.to_string())?;
    insert_message(&mut tx, &user_message)
        .await
        .map_err(|err| err.to_string())?;
    tx.commit().await.map_err(|err| err.to_string())?;
    Ok(run)
}

fn support_choice_event(session: &Session, run: &Run, prompt: &str) -> Option<(Message, Event)> {
    if !prompt.contains("订单") {
        return None;
    }
    let choices = vec![
        "待支付订单".to_string(),
        "已支付未到账".to_string(),
        "退款进度".to_string(),
    ];
    let message = Message {
        id: format!("msg_{}", Uuid::new_v4()),
        session_id: session.id.clone(),
        run_id: run.id.clone(),
        role: "assistant".to_string(),
        message_type: MessageType::RichContent,
        text: "你想先看哪一类？".to_string(),
        payload: serde_json::json!({
            "message_type": "choice",
            "message": "你想先看哪一类？",
            "choices": choices
        }),
        created_at: Utc::now(),
    };
    let event = Event::default().event("message").data(
        serde_json::json!({
            "type": "choice",
            "message": "你想先看哪一类？",
            "choices": ["待支付订单", "已支付未到账", "退款进度"]
        })
        .to_string(),
    );
    Some((message, event))
}

fn support_widget_event(
    session: &Session,
    run: &Run,
    tool_outputs: &[serde_json::Value],
) -> Option<(Message, Event)> {
    let first = tool_outputs.first()?;
    let payload = serde_json::json!({
        "title": "订单协助建议",
        "description": "请先确认以下信息",
        "items": [
            { "label": "工具", "value": first.get("tool").and_then(|value| value.as_str()).unwrap_or("unknown") },
            { "label": "结果", "value": first.get("payload").and_then(|value| value.get("response_status")).and_then(|value| value.as_i64()).unwrap_or_default().to_string() }
        ]
    });
    let message = Message {
        id: format!("msg_{}", Uuid::new_v4()),
        session_id: session.id.clone(),
        run_id: run.id.clone(),
        role: "assistant".to_string(),
        message_type: MessageType::Widget,
        text: "订单协助建议".to_string(),
        payload: payload.clone(),
        created_at: Utc::now(),
    };
    let event = Event::default()
        .event("message")
        .data(serde_json::json!({ "type": "widget", "widget_payload": payload }).to_string());
    Some((message, event))
}

fn is_handoff_prompt(prompt: &str) -> bool {
    let keywords = ["退款", "投诉", "人工"];
    keywords.iter().any(|keyword| prompt.contains(keyword))
}

fn support_tool_specs() -> Vec<ToolSpec> {
    let Some(base_url) = env::var("LBADP_AGENT_TOOLS_BASE_URL").ok() else {
        return Vec::new();
    };
    let endpoints = [
        "get-user-profile",
        "get-membership-status",
        "list-recent-orders",
        "get-order-detail",
        "get-learning-progress",
        "get-recent-learning-failures",
        "create-support-escalation",
    ];
    endpoints
        .iter()
        .map(|name| ToolSpec {
            name: name.replace('-', "_"),
            description: format!("Qingning support tool {name}"),
            transport: "http_json".to_string(),
            endpoint: format!("{base_url}/{name}"),
            input_schema: serde_json::json!({ "type": "object" }),
            output_schema: serde_json::json!({ "type": "object" }),
            auth_scope: "support".to_string(),
            timeout_ms: if *name == "create-support-escalation" {
                5000
            } else {
                2000
            },
            audit_policy: "standard".to_string(),
            redaction_policy: "none".to_string(),
        })
        .collect()
}

async fn execute_support_tools(
    state: &AppState,
    run: &Run,
    tools: &[ToolSpec],
    tool_calls: Vec<adp_contracts::NormalizedToolCall>,
) -> Result<Vec<serde_json::Value>, String> {
    let mut outputs = Vec::new();
    for tool_call in tool_calls {
        let Some(tool_spec) = tools
            .iter()
            .find(|tool| tool.name == tool_call.name)
            .cloned()
        else {
            continue;
        };
        let response = state
            .http_client
            .post(format!("{}/v1/tools/invoke", state.tool_executor_url))
            .timeout(Duration::from_secs(15))
            .json(&ToolInvocationRequest {
                tool: tool_spec,
                payload: tool_call.arguments,
                trace_id: run.trace_id.clone(),
            })
            .send()
            .await
            .map_err(|err| err.to_string())?;
        if !response.status().is_success() {
            return Err(format!("tool executor returned {}", response.status()));
        }
        let record = response
            .json::<ToolInvocationRecord>()
            .await
            .map_err(|err| err.to_string())?;
        persist_tool_invocation(&state.pool, run, &record).await?;
        outputs.push(serde_json::json!({
            "tool": record.tool_name,
            "payload": record.payload
        }));
    }
    Ok(outputs)
}

async fn persist_support_message(pool: &PgPool, message: &Message) -> Result<(), String> {
    sqlx::query(
        r#"
        insert into messages (id, session_id, run_id, role, message_type, text, payload_json, created_at)
        values ($1, $2, $3, $4, $5, $6, $7, $8)
        "#,
    )
    .bind(&message.id)
    .bind(&message.session_id)
    .bind(&message.run_id)
    .bind(&message.role)
    .bind(message_type_value(message.message_type))
    .bind(&message.text)
    .bind(sqlx::types::Json(message.payload.clone()))
    .bind(message.created_at)
    .execute(pool)
    .await
    .map_err(|err| err.to_string())?;
    Ok(())
}

async fn mark_run_completed(pool: &PgPool, run_id: &str) -> Result<(), sqlx::Error> {
    sqlx::query("update runs set status = $1, current_step = $2, finished_at = $3 where id = $4")
        .bind(run_status_value(RunStatus::Completed))
        .bind("completed")
        .bind(Utc::now())
        .bind(run_id)
        .execute(pool)
        .await?;
    Ok(())
}

async fn send_support_error(
    tx: &mpsc::Sender<Result<Event, Infallible>>,
    message: &str,
    retryable: bool,
    internal: Option<String>,
) -> Result<(), mpsc::error::SendError<Result<Event, Infallible>>> {
    let payload = serde_json::json!({
        "type": "error",
        "message": message,
        "retryable": retryable,
        "internal": internal,
    });
    tx.send(Ok(Event::default()
        .event("message")
        .data(payload.to_string())))
        .await
}

async fn send_done(
    tx: &mpsc::Sender<Result<Event, Infallible>>,
    session_id: &str,
    run_id: &str,
) -> Result<(), mpsc::error::SendError<Result<Event, Infallible>>> {
    tx.send(Ok(Event::default().event("done").data(
        serde_json::json!({
            "session_id": session_id,
            "run_id": run_id,
            "completed_at": Utc::now()
        })
        .to_string(),
    )))
    .await
}

async fn execute_run(state: AppState, session: Session, run: Run, prompt: String) {
    let tools = match load_bound_tools(&state.pool, &session.app, &session.assistant).await {
        Ok(tools) => tools,
        Err(err) => {
            fail_run(&state, &run, "tool_load_failed", &err.to_string()).await;
            return;
        }
    };

    let model_response = match call_model_gateway(&state, &run.trace_id, &prompt, &tools).await {
        Ok(response) => response,
        Err(err) => {
            fail_run(&state, &run, "model_gateway_failed", &err).await;
            return;
        }
    };

    let final_text = if model_response.tool_calls.is_empty() {
        model_response.text
    } else {
        match execute_tools_and_finalize(&state, &session, &run, &prompt, tools, model_response)
            .await
        {
            Ok(text) => text,
            Err(err) => {
                fail_run(&state, &run, "tool_execution_failed", &err).await;
                return;
            }
        }
    };

    if let Err(err) = complete_run(&state, &session, &run, &final_text).await {
        error!(?err, run_id = %run.id, "failed to complete run");
    }
}

async fn load_bound_tools(
    pool: &PgPool,
    app_id: &str,
    assistant_id: &str,
) -> Result<Vec<ToolSpec>, sqlx::Error> {
    let rows = sqlx::query(
        r#"
        select td.name, td.description, td.transport, td.endpoint,
               td.input_schema_json, td.output_schema_json, td.auth_scope,
               td.timeout_ms, td.audit_policy, td.redaction_policy
        from tool_bindings tb
        join tool_definitions td on td.id = tb.tool_id
        where tb.app_id = $1 and tb.assistant_id = $2
        order by td.name asc
        "#,
    )
    .bind(app_id)
    .bind(assistant_id)
    .fetch_all(pool)
    .await?;

    Ok(rows
        .into_iter()
        .map(|row| ToolSpec {
            name: row.get("name"),
            description: row.get("description"),
            transport: row.get("transport"),
            endpoint: row.get("endpoint"),
            input_schema: row
                .get::<sqlx::types::Json<serde_json::Value>, _>("input_schema_json")
                .0,
            output_schema: row
                .get::<sqlx::types::Json<serde_json::Value>, _>("output_schema_json")
                .0,
            auth_scope: row.get("auth_scope"),
            timeout_ms: row.get::<i32, _>("timeout_ms") as u64,
            audit_policy: row.get("audit_policy"),
            redaction_policy: row.get("redaction_policy"),
        })
        .collect())
}

async fn call_model_gateway(
    state: &AppState,
    trace_id: &str,
    prompt: &str,
    tools: &[ToolSpec],
) -> Result<GatewayResponse, String> {
    let provider = if env::var("OPENAI_API_KEY").is_ok() {
        "hosted-openai"
    } else {
        "openai-compatible"
    };
    let payload = GatewayRequest {
        provider: provider.to_string(),
        prompt: prompt.to_string(),
        tools: tools.to_vec(),
        trace_id: trace_id.to_string(),
    };

    let response = state
        .http_client
        .post(format!("{}/v1/chat", state.model_gateway_url))
        .timeout(Duration::from_secs(15))
        .json(&payload)
        .send()
        .await
        .map_err(|err| err.to_string())?;

    if !response.status().is_success() {
        return Err(format!(
            "model gateway returned status {}",
            response.status()
        ));
    }

    response
        .json::<GatewayResponse>()
        .await
        .map_err(|err| err.to_string())
}

async fn execute_tools_and_finalize(
    state: &AppState,
    session: &Session,
    run: &Run,
    prompt: &str,
    tools: Vec<ToolSpec>,
    model_response: GatewayResponse,
) -> Result<String, String> {
    let mut tool_outputs = Vec::new();
    for tool_call in model_response.tool_calls {
        let Some(tool_spec) = tools
            .iter()
            .find(|tool| tool.name == tool_call.name)
            .cloned()
        else {
            warn!(tool = %tool_call.name, "tool call requested unknown tool");
            continue;
        };

        let payload = ToolInvocationRequest {
            tool: tool_spec.clone(),
            payload: tool_call.arguments.clone(),
            trace_id: run.trace_id.clone(),
        };
        let response = state
            .http_client
            .post(format!("{}/v1/tools/invoke", state.tool_executor_url))
            .timeout(Duration::from_secs(15))
            .json(&payload)
            .send()
            .await
            .map_err(|err| err.to_string())?;

        if !response.status().is_success() {
            return Err(format!(
                "tool executor returned status {} for {}",
                response.status(),
                tool_call.name
            ));
        }

        let record = response
            .json::<ToolInvocationRecord>()
            .await
            .map_err(|err| err.to_string())?;
        persist_tool_invocation(&state.pool, run, &record).await?;
        tool_outputs.push(serde_json::json!({
            "tool": record.tool_name,
            "payload": record.payload
        }));
    }

    let followup_prompt = format!(
        "{prompt}\n\nTool outputs:\n{}",
        serde_json::to_string_pretty(&tool_outputs).unwrap_or_default()
    );

    let final_response = call_model_gateway(state, &run.trace_id, &followup_prompt, &[])
        .await
        .map_err(|err| err.to_string())?;

    let progress_message = Message {
        id: format!("msg_{}", Uuid::new_v4()),
        session_id: session.id.clone(),
        run_id: run.id.clone(),
        role: "assistant".to_string(),
        message_type: MessageType::Progress,
        text: "Tool execution completed".to_string(),
        payload: serde_json::json!({ "step": "lbadp-tool-executor", "tool_outputs": tool_outputs }),
        created_at: Utc::now(),
    };
    let mut tx = state.pool.begin().await.map_err(|err| err.to_string())?;
    insert_message(&mut tx, &progress_message)
        .await
        .map_err(|err| err.to_string())?;
    tx.commit().await.map_err(|err| err.to_string())?;

    let event = RunEvent {
        id: format!("event_{}", Uuid::new_v4()),
        event_type: "message.completed".to_string(),
        tenant: session.tenant.clone(),
        app: session.app.clone(),
        assistant: session.assistant.clone(),
        session_id: session.id.clone(),
        run_id: run.id.clone(),
        trace_id: run.trace_id.clone(),
        payload: serde_json::json!({
            "message_type": "progress",
            "message_id": progress_message.id
        }),
        created_at: Utc::now(),
    };
    publish_run_event(state, &event).await;

    Ok(final_response.text)
}

async fn persist_tool_invocation(
    pool: &PgPool,
    run: &Run,
    record: &ToolInvocationRecord,
) -> Result<(), String> {
    sqlx::query(
        r#"
        insert into tool_invocations (id, run_id, tool_name, transport, status, trace_id, payload_json, created_at)
        values ($1, $2, $3, $4, $5, $6, $7, $8)
        "#,
    )
    .bind(&record.id)
    .bind(&run.id)
    .bind(&record.tool_name)
    .bind(&record.transport)
    .bind(&record.status)
    .bind(&record.trace_id)
    .bind(sqlx::types::Json(record.payload.clone()))
    .bind(Utc::now())
    .execute(pool)
    .await
    .map_err(|err| err.to_string())?;
    Ok(())
}

async fn complete_run(
    state: &AppState,
    session: &Session,
    run: &Run,
    final_text: &str,
) -> Result<(), sqlx::Error> {
    let final_message = Message {
        id: format!("msg_{}", Uuid::new_v4()),
        session_id: session.id.clone(),
        run_id: run.id.clone(),
        role: "assistant".to_string(),
        message_type: MessageType::Text,
        text: final_text.to_string(),
        payload: serde_json::json!({}),
        created_at: Utc::now(),
    };
    let run_completed_event = RunEvent {
        id: format!("event_{}", Uuid::new_v4()),
        event_type: "run.completed".to_string(),
        tenant: session.tenant.clone(),
        app: session.app.clone(),
        assistant: session.assistant.clone(),
        session_id: session.id.clone(),
        run_id: run.id.clone(),
        trace_id: run.trace_id.clone(),
        payload: serde_json::json!({
            "message_id": final_message.id,
            "status": "completed"
        }),
        created_at: Utc::now(),
    };

    let mut tx = state.pool.begin().await?;
    sqlx::query("update runs set status = $1, current_step = $2, finished_at = $3 where id = $4")
        .bind(run_status_value(RunStatus::Completed))
        .bind("completed")
        .bind(Utc::now())
        .bind(&run.id)
        .execute(&mut *tx)
        .await?;
    insert_message(&mut tx, &final_message).await?;
    insert_run_event(&mut tx, &run_completed_event).await?;
    tx.commit().await?;

    publish_run_event(state, &run_completed_event).await;
    Ok(())
}

async fn fail_run(state: &AppState, run: &Run, error_code: &str, error_message: &str) {
    let _ = sqlx::query(
        "update runs set status = $1, current_step = $2, error_code = $3, error_message = $4, finished_at = $5 where id = $6",
    )
    .bind(run_status_value(RunStatus::Failed))
    .bind("failed")
    .bind(error_code)
    .bind(error_message)
    .bind(Utc::now())
    .bind(&run.id)
    .execute(&state.pool)
    .await;

    let event = RunEvent {
        id: format!("event_{}", Uuid::new_v4()),
        event_type: "run.failed".to_string(),
        tenant: String::new(),
        app: String::new(),
        assistant: String::new(),
        session_id: run.session_id.clone(),
        run_id: run.id.clone(),
        trace_id: run.trace_id.clone(),
        payload: serde_json::json!({
            "error_code": error_code,
            "error_message": error_message
        }),
        created_at: Utc::now(),
    };
    publish_run_event(state, &event).await;
}

async fn publish_run_event(state: &AppState, event: &RunEvent) {
    match serde_json::to_vec(event) {
        Ok(bytes) => {
            if let Err(err) = state
                .nats_client
                .publish(state.run_events_subject.clone(), bytes.into())
                .await
            {
                error!(?err, "failed to publish run event");
            }
        }
        Err(err) => {
            error!(?err, "failed to serialize run event");
        }
    }
}

async fn fetch_session(pool: &PgPool, session_id: &str) -> Result<Option<Session>, sqlx::Error> {
    let query = sqlx::query(
        r#"
        select id, tenant, app, assistant, user_ref, session_ref, channel, trace_id, status, created_at
        from sessions where id = $1
        "#,
    )
    .bind(session_id);

    let row = query.fetch_optional(pool).await?;
    Ok(row.map(|row| Session {
        id: row.get("id"),
        tenant: row.get("tenant"),
        app: row.get("app"),
        assistant: row.get("assistant"),
        user_ref: row.get("user_ref"),
        session_ref: row.get("session_ref"),
        channel: row.get("channel"),
        trace_id: row.get("trace_id"),
        status: parse_run_status(row.get::<String, _>("status")),
        created_at: row.get("created_at"),
    }))
}

async fn insert_message(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    message: &Message,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"
        insert into messages (id, session_id, run_id, role, message_type, text, payload_json, created_at)
        values ($1, $2, $3, $4, $5, $6, $7, $8)
        "#,
    )
    .bind(&message.id)
    .bind(&message.session_id)
    .bind(&message.run_id)
    .bind(&message.role)
    .bind(message_type_value(message.message_type))
    .bind(&message.text)
    .bind(sqlx::types::Json(message.payload.clone()))
    .bind(message.created_at)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn insert_run_event(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    event: &RunEvent,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"
        insert into run_events (id, run_id, event_type, trace_id, payload_json, created_at)
        values ($1, $2, $3, $4, $5, $6)
        "#,
    )
    .bind(&event.id)
    .bind(&event.run_id)
    .bind(&event.event_type)
    .bind(&event.trace_id)
    .bind(sqlx::types::Json(event.payload.clone()))
    .bind(event.created_at)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

fn run_status_value(status: RunStatus) -> &'static str {
    match status {
        RunStatus::Queued => "queued",
        RunStatus::Running => "running",
        RunStatus::WaitingUser => "waiting_user",
        RunStatus::WaitingTool => "waiting_tool",
        RunStatus::WaitingHandoff => "waiting_handoff",
        RunStatus::Completed => "completed",
        RunStatus::Failed => "failed",
        RunStatus::Cancelled => "cancelled",
    }
}

fn parse_run_status(value: String) -> RunStatus {
    match value.as_str() {
        "queued" => RunStatus::Queued,
        "running" => RunStatus::Running,
        "waiting_user" => RunStatus::WaitingUser,
        "waiting_tool" => RunStatus::WaitingTool,
        "waiting_handoff" => RunStatus::WaitingHandoff,
        "completed" => RunStatus::Completed,
        "failed" => RunStatus::Failed,
        "cancelled" => RunStatus::Cancelled,
        _ => RunStatus::Failed,
    }
}

fn message_type_value(value: MessageType) -> &'static str {
    match value {
        MessageType::Text => "text",
        MessageType::RichContent => "rich_content",
        MessageType::Widget => "widget",
        MessageType::Progress => "progress",
        MessageType::HandoffNotice => "handoff_notice",
        MessageType::Error => "error",
    }
}

fn parse_message_type(value: String) -> MessageType {
    match value.as_str() {
        "text" => MessageType::Text,
        "rich_content" => MessageType::RichContent,
        "widget" => MessageType::Widget,
        "progress" => MessageType::Progress,
        "handoff_notice" => MessageType::HandoffNotice,
        "error" => MessageType::Error,
        _ => MessageType::Error,
    }
}

#[allow(dead_code)]
fn _parse_time(value: DateTime<Utc>) -> DateTime<Utc> {
    value
}
