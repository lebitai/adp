import type { AuditLog, RunSummary } from "./types";

const CONTROL_PLANE_BASE_URL =
  import.meta.env.VITE_CONTROL_PLANE_BASE_URL ?? "http://localhost:8080";

export async function fetchRuns(): Promise<RunSummary[]> {
  const response = await fetch(`${CONTROL_PLANE_BASE_URL}/v1/runs`);
  if (!response.ok) {
    throw new Error("Failed to load runs");
  }
  const data = (await response.json()) as { items: RunSummary[] };
  return data.items;
}

export async function fetchAuditLogs(): Promise<AuditLog[]> {
  const response = await fetch(`${CONTROL_PLANE_BASE_URL}/v1/audit-logs`);
  if (!response.ok) {
    throw new Error("Failed to load audit logs");
  }
  const data = (await response.json()) as { items: AuditLog[] };
  return data.items;
}

