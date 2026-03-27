# LebitADP Webhook Consumer Example

Example service:

- `/Users/xiaoli/agentops/lebitai/agent/apps/lbadp-webhook-receiver-example/main.go`

What it demonstrates:

- Verify `x-lbadp-signature`
- Verify `x-lbadp-delivery-id`
- Replay protection with in-memory TTL cache
- Accept `POST /webhooks/lbadp`

Required environment variable:

- `LBADP_WEBHOOK_SIGNING_SECRET`

Run locally:

```bash
LBADP_WEBHOOK_SIGNING_SECRET=replace-me go run ./apps/lbadp-webhook-receiver-example
```

