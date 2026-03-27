# LebitADP Observability

## Stack

- `lbadp-otel-collector`
- `lbadp-prometheus`
- `lbadp-loki`
- `lbadp-tempo`
- `lbadp-grafana`
- `lbadp-alertmanager`

Namespace:

- `lbadp-k8s-observability`

## Trace and correlation

- External propagation standard: W3C `traceparent`
- Platform correlation fields:
  - `trace_id`
  - `run_id`
  - `session_id`
  - `event_id`
  - `delivery_id`
- Required trace attributes:
  - `lbadp.tenant`
  - `lbadp.app`
  - `lbadp.assistant`
  - `lbadp.session_id`
  - `lbadp.run_id`
  - `lbadp.event_id`
  - `lbadp.delivery_id`

## Logs

- All services emit structured JSON logs
- Required fields:
  - `service`
  - `trace_id`
  - `run_id`
  - `session_id`
  - `event_id`
  - `delivery_id`
  - `level`
  - `message`
- Log backend: Loki
- Do not index `trace_id`, `run_id`, or `session_id` as Loki labels

## Metrics

- Prefix: `lbadp_`
- Required metric groups:
  - HTTP request totals and latency
  - run lifecycle counters
  - model gateway latency and failures
  - tool invocation latency and failures
  - delivery dead-letter counters
  - NATS backlog and publish failures

## Audit and operational visibility

- `audit_logs` remain in PostgreSQL
- Runtime logs remain in Loki
- Use `trace_id` and `run_id` to join:
  - control-plane actions
  - runtime events
  - tool invocations
  - delivery attempts

## Dashboards

- `lbadp-platform-overview`
- `lbadp-runtime-overview`
- `lbadp-model-gateway-overview`
- `lbadp-tool-executor-overview`
- `lbadp-event-dispatcher-overview`
- `lbadp-audit-overview`

