import { useState } from "react";
import { Badge } from "./ui";
import { redactUrls, type TailscaleStatus } from "./workbench";

const statuses = {
  missing: {
    label: "未安装",
    help: "安装并打开 Tailscale 后刷新状态。",
    tone: "warn",
  },
  unavailable: {
    label: "不可用",
    help: "请检查本机的 Tailscale 应用，再刷新状态。",
    tone: "bad",
  },
  disconnected: {
    label: "未连接",
    help: "在 Tailscale 应用中连接后刷新状态。",
    tone: "warn",
  },
  connected: { label: "已连接", help: null, tone: "good" },
} as const;

export function Tailscale({
  status,
  available,
  busy,
  apply,
}: {
  status: TailscaleStatus | null;
  available: boolean;
  busy: boolean;
  apply: (ip: string | null) => Promise<boolean>;
}) {
  const [draft, setDraft] = useState<string | null>(null);
  const connection = status ? statuses[status.state] : null;
  const currentIp = status?.currentExit ?? "";
  const exits = status?.exits ?? [];
  const currentExit = exits.find((exit) => exit.ip === currentIp);
  const selectedIp = draft ?? currentIp;
  const selectedExit = exits.find((exit) => exit.ip === selectedIp);
  const canChoose = available && status?.state === "connected";
  const changed = selectedIp !== currentIp;
  const invalidChoice = Boolean(selectedIp && !selectedExit?.online);

  async function applyExit() {
    if (await apply(selectedIp || null)) {
      setDraft(null);
    }
  }

  return (
    <div className="page-stack">
      <section className="panel" aria-labelledby="tailscale-heading">
        <div className="panel-heading">
          <h2 id="tailscale-heading">本机连接</h2>
          <Badge
            text={connection?.label ?? "状态待同步"}
            tone={connection?.tone}
          />
        </div>
        {connection?.help && <p>{connection.help}</p>}
        {status?.message && <p>{redactUrls(status.message)}</p>}
        <dl className="status-details">
          <div>
            <dt>Tailscale IP</dt>
            <dd className="ip-list">
              {status?.ips.length
                ? status.ips.map((ip) => <code key={ip}>{ip}</code>)
                : "—"}
            </dd>
          </div>
          <div>
            <dt>当前出口</dt>
            <dd>
              {currentExit?.name ||
                currentIp ||
                (status ? "未使用出口节点" : "—")}
              {currentExit && <code className="exit-ip">{currentExit.ip}</code>}
            </dd>
          </div>
        </dl>
      </section>

      <section className="panel exit-panel" aria-labelledby="exit-heading">
        <div className="panel-heading">
          <h2 id="exit-heading">系统出口节点</h2>
          <Badge text="整台 Mac" />
        </div>
        <p id="exit-scope">应用后，所选出口将用于这台 Mac 的系统网络流量。</p>
        <div className="exit-form">
          <div>
            <label className="field-label" htmlFor="exit-node">
              Tailscale 出口节点
            </label>
            <select
              id="exit-node"
              className="field"
              value={selectedIp}
              disabled={!canChoose}
              aria-describedby="exit-scope"
              onChange={(event) => setDraft(event.currentTarget.value)}
            >
              <option value="">不使用出口节点</option>
              {selectedIp && !selectedExit && (
                <option value={selectedIp} disabled>
                  {selectedIp} · 不可用
                </option>
              )}
              {exits.map((exit) => (
                <option key={exit.ip} value={exit.ip} disabled={!exit.online}>
                  {exit.name} · {exit.ip}
                  {exit.online ? "" : " · 离线"}
                </option>
              ))}
            </select>
          </div>
          <button
            className="button button--primary"
            type="button"
            disabled={!canChoose || !changed || invalidChoice}
            onClick={() => void applyExit()}
          >
            {busy ? "正在应用…" : "应用到此 Mac"}
          </button>
        </div>
        {status?.state === "connected" &&
          exits.every((exit) => !exit.online) && (
            <p>当前没有在线的出口节点。</p>
          )}
        {changed && invalidChoice && (
          <p className="field-error" role="status">
            所选出口不可用，请重新选择。
          </p>
        )}
      </section>
    </div>
  );
}
