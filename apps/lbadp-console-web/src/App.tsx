import type { ReactNode } from "react";
import { useEffect, useState } from "react";
import { fetchAuditLogs, fetchRuns } from "./api";
import type { AuditLog, RunSummary } from "./types";

const navItems = [
  "Apps",
  "Assistants",
  "Releases",
  "Tools",
  "Webhooks",
  "Runs",
  "Audit Logs",
  "System",
];

const mockApps = [
  { id: "app_demo", name: "Demo Product", slug: "demo-product" },
  { id: "app_lab", name: "Lab Product", slug: "lab-product" },
];

export default function App() {
  const [runs, setRuns] = useState<RunSummary[]>([]);
  const [auditLogs, setAuditLogs] = useState<AuditLog[]>([]);
  const [error, setError] = useState<string>("");

  useEffect(() => {
    void Promise.all([fetchRuns(), fetchAuditLogs()])
      .then(([runItems, auditItems]) => {
        setRuns(runItems);
        setAuditLogs(auditItems);
      })
      .catch((reason: unknown) => {
        setError(reason instanceof Error ? reason.message : "Unknown error");
      });
  }, []);

  return (
    <div className="shell">
      <aside className="sidebar">
        <div className="brand">
          <p className="eyebrow">LebitADP</p>
          <h1>Control Console</h1>
        </div>
        <nav>
          {navItems.map((item) => (
            <button className="nav-item" key={item} type="button">
              {item}
            </button>
          ))}
        </nav>
      </aside>

      <main className="content">
        <header className="hero">
          <div>
            <p className="eyebrow">Tenant Workspace</p>
            <h2>Platform management and runtime observability</h2>
          </div>
          <div className="hero-stats">
            <article>
              <span>Apps</span>
              <strong>{mockApps.length}</strong>
            </article>
            <article>
              <span>Runs</span>
              <strong>{runs.length}</strong>
            </article>
            <article>
              <span>Audit Logs</span>
              <strong>{auditLogs.length}</strong>
            </article>
          </div>
        </header>

        {error ? <section className="error-banner">{error}</section> : null}

        <section className="grid">
          <Panel title="Apps">
            <ul className="stack-list">
              {mockApps.map((app) => (
                <li key={app.id}>
                  <strong>{app.name}</strong>
                  <span>{app.slug}</span>
                </li>
              ))}
            </ul>
          </Panel>

          <Panel title="Assistant release checklist">
            <ul className="stack-list">
              <li>
                <strong>Version management</strong>
                <span>Create versions and promote releases by channel profile.</span>
              </li>
              <li>
                <strong>Tool binding</strong>
                <span>Bind product-neutral tools to assistants and apps.</span>
              </li>
              <li>
                <strong>Webhook delivery</strong>
                <span>Configure callback endpoints and inspect delivery attempts.</span>
              </li>
            </ul>
          </Panel>

          <Panel title="Recent runs">
            <table className="table">
              <thead>
                <tr>
                  <th>Run</th>
                  <th>Status</th>
                  <th>Trace</th>
                </tr>
              </thead>
              <tbody>
                {runs.map((run) => (
                  <tr key={run.id}>
                    <td>{run.id}</td>
                    <td>{run.status}</td>
                    <td>{run.trace_id}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </Panel>

          <Panel title="Audit logs">
            <table className="table">
              <thead>
                <tr>
                  <th>Actor</th>
                  <th>Action</th>
                  <th>Target</th>
                </tr>
              </thead>
              <tbody>
                {auditLogs.map((log) => (
                  <tr key={log.id}>
                    <td>{log.actor}</td>
                    <td>{log.action}</td>
                    <td>{log.target}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </Panel>
        </section>
      </main>
    </div>
  );
}

function Panel({
  title,
  children,
}: {
  title: string;
  children: ReactNode;
}) {
  return (
    <section className="panel">
      <div className="panel-header">
        <h3>{title}</h3>
      </div>
      {children}
    </section>
  );
}
