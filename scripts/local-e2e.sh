#!/usr/bin/env bash

set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
POSTGRES_CONTAINER="lbadp-postgres-e2e"
NATS_CONTAINER="lbadp-nats-e2e"
CONTROL_PLANE_LOG="/tmp/lbadp-control-plane-api.log"
RUNTIME_API_LOG="/tmp/lbadp-runtime-api.log"
MODEL_GATEWAY_LOG="/tmp/lbadp-model-gateway.log"
TOOL_EXECUTOR_LOG="/tmp/lbadp-tool-executor.log"
EVENT_DISPATCHER_LOG="/tmp/lbadp-event-dispatcher.log"
WEBHOOK_RECEIVER_LOG="/tmp/lbadp-webhook-receiver.log"
TOOL_MOCK_LOG="/tmp/lbadp-local-tool-mock.log"

CONTROL_PLANE_PID=""
RUNTIME_API_PID=""
MODEL_GATEWAY_PID=""
TOOL_EXECUTOR_PID=""
EVENT_DISPATCHER_PID=""
WEBHOOK_RECEIVER_PID=""
TOOL_MOCK_PID=""

cleanup() {
  set +e
  for pid in \
    "$CONTROL_PLANE_PID" \
    "$RUNTIME_API_PID" \
    "$MODEL_GATEWAY_PID" \
    "$TOOL_EXECUTOR_PID" \
    "$EVENT_DISPATCHER_PID" \
    "$WEBHOOK_RECEIVER_PID" \
    "$TOOL_MOCK_PID"; do
    if [[ -n "${pid}" ]] && kill -0 "${pid}" >/dev/null 2>&1; then
      kill "${pid}" >/dev/null 2>&1 || true
      wait "${pid}" >/dev/null 2>&1 || true
    fi
  done

  docker rm -f "${POSTGRES_CONTAINER}" "${NATS_CONTAINER}" >/dev/null 2>&1 || true
}
trap cleanup EXIT

log() {
  printf '[local-e2e] %s\n' "$*"
}

require_cmd() {
  if ! command -v "$1" >/dev/null 2>&1; then
    printf 'missing required command: %s\n' "$1" >&2
    exit 1
  fi
}

wait_for_http() {
  local url="$1"
  local name="$2"
  for _ in $(seq 1 60); do
    if curl -sf "${url}" >/dev/null 2>&1; then
      log "${name} is ready"
      return 0
    fi
    sleep 1
  done
  printf '%s did not become ready: %s\n' "${name}" "${url}" >&2
  exit 1
}

json_field() {
  local json="$1"
  local path="$2"
  python3 - <<'PY' "$json" "$path"
import json, sys
value = json.loads(sys.argv[1])
path = sys.argv[2].split(".")
for part in path:
    value = value[part]
print(value)
PY
}

require_cmd docker
require_cmd curl
require_cmd go
require_cmd cargo
require_cmd python3

log "starting postgres and nats containers"
docker rm -f "${POSTGRES_CONTAINER}" "${NATS_CONTAINER}" >/dev/null 2>&1 || true
docker run -d --rm --name "${POSTGRES_CONTAINER}" \
  -e POSTGRES_USER=lebitadp \
  -e POSTGRES_PASSWORD=lebitadp \
  -e POSTGRES_DB=lebitadp \
  -p 5432:5432 \
  postgres:15-alpine >/dev/null
docker run -d --rm --name "${NATS_CONTAINER}" \
  -p 4222:4222 \
  nats:2.10 -js >/dev/null

log "waiting for postgres"
until docker exec "${POSTGRES_CONTAINER}" pg_isready -U lebitadp -d lebitadp >/dev/null 2>&1; do
  sleep 1
done

log "loading bootstrap schema"
docker exec -i "${POSTGRES_CONTAINER}" psql -U lebitadp -d lebitadp < "${ROOT_DIR}/deploy/postgres/001_init.sql" >/dev/null

log "starting local services"
(
  cd "${ROOT_DIR}" && \
  LISTEN_ADDR=:8080 \
  CONTROL_PLANE_DATABASE_URL=postgres://lebitadp:lebitadp@localhost:5432/lebitadp \
  go run ./apps/lbadp-control-plane-api
) >"${CONTROL_PLANE_LOG}" 2>&1 &
CONTROL_PLANE_PID=$!

(
  cd "${ROOT_DIR}" && \
  cargo run --manifest-path runtime/services/lbadp-model-gateway/Cargo.toml
) >"${MODEL_GATEWAY_LOG}" 2>&1 &
MODEL_GATEWAY_PID=$!

(
  cd "${ROOT_DIR}" && \
  cargo run --manifest-path runtime/services/lbadp-tool-executor/Cargo.toml
) >"${TOOL_EXECUTOR_LOG}" 2>&1 &
TOOL_EXECUTOR_PID=$!

(
  cd "${ROOT_DIR}" && \
  EVENT_DISPATCHER_LISTEN_ADDR=127.0.0.1:8084 \
  CONTROL_PLANE_DATABASE_URL=postgres://lebitadp:lebitadp@localhost:5432/lebitadp \
  NATS_URL=nats://localhost:4222 \
  cargo run --manifest-path runtime/services/lbadp-event-dispatcher/Cargo.toml
) >"${EVENT_DISPATCHER_LOG}" 2>&1 &
EVENT_DISPATCHER_PID=$!

(
  cd "${ROOT_DIR}" && \
  LBADP_WEBHOOK_SIGNING_SECRET=replace-me \
  go run ./apps/lbadp-webhook-receiver-example
) >"${WEBHOOK_RECEIVER_LOG}" 2>&1 &
WEBHOOK_RECEIVER_PID=$!

(
  cd "${ROOT_DIR}" && \
  go run ./apps/lbadp-local-tool-mock
) >"${TOOL_MOCK_LOG}" 2>&1 &
TOOL_MOCK_PID=$!

(
  cd "${ROOT_DIR}" && \
  RUNTIME_DATABASE_URL=postgres://lebitadp:lebitadp@localhost:5432/lebitadp \
  NATS_URL=nats://localhost:4222 \
  LBADP_MODEL_GATEWAY_URL=http://127.0.0.1:8082 \
  LBADP_TOOL_EXECUTOR_URL=http://127.0.0.1:8083 \
  cargo run --manifest-path runtime/services/lbadp-runtime-api/Cargo.toml
) >"${RUNTIME_API_LOG}" 2>&1 &
RUNTIME_API_PID=$!

wait_for_http "http://127.0.0.1:8080/healthz" "control-plane-api"
wait_for_http "http://127.0.0.1:8081/healthz" "runtime-api"
wait_for_http "http://127.0.0.1:8082/healthz" "model-gateway"
wait_for_http "http://127.0.0.1:8083/healthz" "tool-executor"
wait_for_http "http://127.0.0.1:8084/healthz" "event-dispatcher"
wait_for_http "http://127.0.0.1:8090/healthz" "webhook-receiver"
wait_for_http "http://127.0.0.1:8091/healthz" "local-tool-mock"

log "registering app"
APP_JSON="$(curl -sS -X POST http://127.0.0.1:8080/v1/apps \
  -H 'content-type: application/json' \
  -d '{"tenant_id":"tenant_demo","workspace_id":"workspace_demo","name":"Demo App","slug":"demo-app"}')"
APP_ID="$(json_field "${APP_JSON}" "id")"

log "registering tool"
TOOL_JSON="$(curl -sS -X POST http://127.0.0.1:8080/v1/tools \
  -H 'content-type: application/json' \
  -d '{"name":"echo_tool","description":"Echo the incoming payload","transport":"http_json","endpoint":"http://127.0.0.1:8091/tools/echo","input_schema":"{\"type\":\"object\"}","output_schema":"{\"type\":\"object\"}","auth_scope":"public","timeout_ms":2000,"audit_policy":"standard","redaction_policy":"none"}')"
TOOL_ID="$(json_field "${TOOL_JSON}" "id")"

log "registering assistant"
ASSISTANT_JSON="$(curl -sS -X POST http://127.0.0.1:8080/v1/assistants \
  -H 'content-type: application/json' \
  -d "{\"app_id\":\"${APP_ID}\",\"name\":\"Demo Assistant\",\"description\":\"Assistant bound to local tool mock\",\"allowed_tool_ids\":[\"${TOOL_ID}\"],\"model_route\":\"openai-compatible\"}")"
ASSISTANT_ID="$(json_field "${ASSISTANT_JSON}" "id")"

log "binding tool to assistant"
curl -sS -X POST "http://127.0.0.1:8080/v1/apps/${APP_ID}/tool-bindings" \
  -H 'content-type: application/json' \
  -d "{\"assistant_id\":\"${ASSISTANT_ID}\",\"tool_id\":\"${TOOL_ID}\",\"mode\":\"sync\"}" >/dev/null

log "registering webhook endpoint"
curl -sS -X POST "http://127.0.0.1:8080/v1/apps/${APP_ID}/webhook-endpoints" \
  -H 'content-type: application/json' \
  -d '{"url":"http://127.0.0.1:8090/webhooks/lbadp","signing_secret":"replace-me"}' >/dev/null

log "creating session"
SESSION_JSON="$(curl -sS -X POST http://127.0.0.1:8081/v1/sessions \
  -H 'content-type: application/json' \
  -d "{\"tenant\":\"tenant_demo\",\"app\":\"${APP_ID}\",\"assistant\":\"${ASSISTANT_ID}\",\"user_ref\":\"user_demo\",\"session_ref\":\"session_demo_e2e\",\"channel\":\"web\",\"trace_id\":\"trace_demo_e2e\",\"context\":{}}")"
SESSION_ID="$(json_field "${SESSION_JSON}" "id")"

log "appending message"
RUN_JSON="$(curl -sS -X POST "http://127.0.0.1:8081/v1/sessions/${SESSION_ID}/messages" \
  -H 'content-type: application/json' \
  -d '{"trace_id":"trace_demo_e2e","message":"请跑通本地 E2E 链路并调用工具。","context_delta":{}}')"
RUN_ID="$(json_field "${RUN_JSON}" "id")"

log "waiting for async execution"
sleep 5

MESSAGES_JSON="$(curl -sS "http://127.0.0.1:8081/v1/sessions/${SESSION_ID}/messages")"
RUN_ROW="$(docker exec -i "${POSTGRES_CONTAINER}" psql -U lebitadp -d lebitadp -At -F '|' \
  -c "select id, status, current_step, coalesce(error_code,''), coalesce(error_message,'') from runs where id='${RUN_ID}';")"
TOOL_ROW="$(docker exec -i "${POSTGRES_CONTAINER}" psql -U lebitadp -d lebitadp -At -F '|' \
  -c "select tool_name, payload_json->>'response_status' from tool_invocations order by created_at desc limit 1;")"
DELIVERY_ROWS="$(docker exec -i "${POSTGRES_CONTAINER}" psql -U lebitadp -d lebitadp -At -F '|' \
  -c "select event_id, endpoint_url, status, coalesce(response_code::text,''), attempt_number from delivery_attempts order by created_at desc limit 10;")"

log "run row: ${RUN_ROW}"
log "latest tool invocation: ${TOOL_ROW}"
log "delivery attempts:"
printf '%s\n' "${DELIVERY_ROWS}"

printf '\n== SESSION ==\n%s\n' "${SESSION_JSON}"
printf '\n== RUN ==\n%s\n' "${RUN_JSON}"
printf '\n== MESSAGES ==\n%s\n' "${MESSAGES_JSON}"
printf '\n== RUN LOG ROW ==\n%s\n' "${RUN_ROW}"
printf '\n== TOOL INVOCATION ==\n%s\n' "${TOOL_ROW}"
printf '\n== DELIVERY ATTEMPTS ==\n%s\n' "${DELIVERY_ROWS}"

if [[ "${TOOL_ROW}" != *"|200" ]]; then
  printf '\nlocal e2e failed: expected latest tool invocation to return 200\n' >&2
  exit 1
fi

if [[ "${RUN_ROW}" != *"|completed|"* ]]; then
  printf '\nlocal e2e failed: expected run to be completed\n' >&2
  exit 1
fi

log "local end-to-end flow completed successfully"
