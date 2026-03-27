# LebitADP Architecture Overview

LebitADP is a product-neutral agent development platform composed of a Go control plane, a Rust runtime plane, and a web console.

## Core services

- `lbadp-control-plane-api`: manages apps, assistants, tools, webhooks, releases, runs, and audit access
- `lbadp-console-web`: renders the operator-facing console for management and observability
- `lbadp-runtime-api`: accepts sessions and messages, creates runs, and returns message views
- `lbadp-model-gateway`: normalizes hosted and OpenAI-compatible model providers
- `lbadp-tool-executor`: validates and invokes bound tools
- `lbadp-event-dispatcher`: signs and delivers outbound webhook events

## Data model

Control plane entities:

- `tenant`
- `workspace`
- `app`
- `assistant`
- `assistant_version`
- `assistant_release`
- `tool_definition`
- `tool_binding`
- `webhook_endpoint`

Runtime entities:

- `session`
- `run`
- `message`
- `run_event`
- `tool_invocation`
- `delivery_attempt`
- `audit_log`

## Request flow

1. A product creates a `session` through `lbadp-runtime-api`.
2. The product appends a user message and receives an accepted `run`.
3. `lbadp-runtime-api` progresses the run and delegates model work to `lbadp-model-gateway`.
4. `lbadp-model-gateway` returns normalized tool calls or assistant output.
5. `lbadp-tool-executor` executes bound tools when requested.
6. `lbadp-event-dispatcher` signs and delivers webhook events to downstream products.
7. `lbadp-control-plane-api` and `lbadp-console-web` expose management and observability for operators.

## Non-goals in this bootstrap

- No workflow designer
- No multi-agent orchestration
- No platform-hosted MCP server
- No business-specific domain objects
