# LebitADP `adp.lebit.xyz` Infrastructure Checklist

## Core DNS and ingress

- Public domain: `adp.lebit.xyz`
- Ingress name: `lbadp-public-ingress`
- K8s namespaces:
  - `lbadp-k8s-system`
  - `lbadp-k8s-ingress`
  - `lbadp-k8s-observability`
  - `lbadp-k8s-data`
  - `lbadp-k8s-runtime`
  - `lbadp-k8s-control-plane`
  - `lbadp-k8s-integrations`
- Required ingress stack:
  - `ingress-nginx`
  - `cert-manager`
  - `external-dns`

## Core services

- `lbadp-control-plane-api`
- `lbadp-console-web`
- `lbadp-runtime-api`
- `lbadp-model-gateway`
- `lbadp-tool-executor`
- `lbadp-event-dispatcher`

## Required data infrastructure

| Component | Required | Notes |
| --- | --- | --- |
| PostgreSQL | Yes | Primary metadata store for control-plane and runtime |
| Redis | Yes | Short-lived cache and future queue coordination |
| NATS JetStream | Yes | Internal event bus, `lbadp.run_events` subject |
| Object storage | Yes | Driver-based, supports `local`, `s3`, `minio`, `cos`, `oss`, `gcs`, `azure_blob` |

## Object storage policy

- First-stage bootstrap can use `LBADP_OBJECT_STORE_DRIVER=local`
- Production should use third-party object storage
- Supported drivers:
  - `local`
  - `s3`
  - `minio`
  - `cos`
  - `oss`
  - `gcs`
  - `azure_blob`

## Required configuration

- `CONTROL_PLANE_DATABASE_URL`
- `RUNTIME_DATABASE_URL`
- `NATS_URL`
- `LBADP_NATS_SUBJECT_RUN_EVENTS`
- `REDIS_URL`
- `LBADP_OBJECT_STORE_DRIVER`
- `LBADP_OBJECT_STORE_ENDPOINT`
- `LBADP_OBJECT_STORE_BUCKET`
- `LBADP_OBJECT_STORE_ACCESS_KEY`
- `LBADP_OBJECT_STORE_SECRET_KEY`

## Kubernetes baseline

- Cloud VM based self-managed Kubernetes
- At least 3 control-plane nodes and 3 worker nodes
- All core services with at least 2 replicas
- HPA for `lbadp-control-plane-api` and `lbadp-runtime-api`
- KEDA for event-driven scale-out of `lbadp-tool-executor` and `lbadp-event-dispatcher`
- Cluster Autoscaler for node pool elasticity

## Entry routing

- `/` -> `lbadp-console-web`
- `/v1/apps*`, `/v1/assistants*`, `/v1/tools*`, `/v1/audit-logs` -> `lbadp-control-plane-api`
- `/v1/sessions*`, `/v1/runs*` -> `lbadp-runtime-api`

## Current repo deliverables

- Raw manifests: `deploy/k8s/base/`
- Helm chart: `deploy/helm/lbadp/`
- Bootstrap database schema: `deploy/postgres/001_init.sql`

