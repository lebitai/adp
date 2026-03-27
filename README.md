# LebitADP

LebitADP is a product-neutral agent development platform bootstrap.

## Services

- `lbadp-control-plane-api`: Go control plane API for apps, assistants, tools, releases, runs, and audit queries
- `lbadp-console-web`: React control console for management and observability
- `lbadp-runtime-api`: Rust runtime ingress for sessions, messages, and run views
- `lbadp-model-gateway`: Rust model gateway with normalized provider responses
- `lbadp-tool-executor`: Rust tool execution gateway
- `lbadp-event-dispatcher`: Rust webhook delivery service

## Local development

```bash
go test ./...
cargo test --manifest-path runtime/Cargo.toml
docker compose -f deploy/docker-compose.yml up -d
```

## Contracts

- Proto contracts live under `proto/adp/`
- HTTP/OpenAPI contracts live under `proto/openapi/lebitadp.yaml`
