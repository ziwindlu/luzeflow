import { Badge } from "./ui";
import {
  NETWORK_SWITCHES,
  type NetworkSwitchAction,
  type NetworkSwitchStatus,
  redactUrls,
  type Snapshot,
  type SubmitWorkbench,
} from "./workbench";

const stateLabels: Record<NetworkSwitchStatus["state"], string> = {
  off: "已关闭",
  on: "已开启",
  recoveryRequired: "待恢复",
};

export function NetworkSwitch({
  action,
  snapshot,
  available,
  pending,
  submit,
}: {
  action: NetworkSwitchAction;
  snapshot: Snapshot | null;
  available: boolean;
  pending: boolean;
  submit: SubmitWorkbench;
}) {
  const { field, name } = NETWORK_SWITCHES[action];
  const status = snapshot?.[field];
  const state = status?.state;
  const needsKernel =
    state === "off" && !(snapshot?.profile && snapshot.running);
  const recovering = state === "recoveryRequired";
  const heading = `${field}-heading`;
  const detail = `${field}-status`;

  return (
    <section className="panel" aria-labelledby={heading}>
      <div className="network-switch-heading">
        <h2 id={heading}>{name}</h2>
        <button
          className="network-switch"
          type="button"
          role="switch"
          aria-checked={state === "on"}
          aria-labelledby={heading}
          aria-describedby={detail}
          disabled={
            !available || pending || !state || needsKernel || recovering
          }
          onClick={() => void submit({ action, enabled: state === "off" })}
        />
      </div>
      <div id={detail} role="status">
        <Badge
          text={pending ? "处理中…" : state ? stateLabels[state] : "状态待确认"}
          tone={
            recovering
              ? "warn"
              : !pending && state === "on"
                ? "good"
                : "neutral"
          }
        />
        {status?.message && <p>{redactUrls(status.message)}</p>}
        {recovering && !status?.message && <p>上次操作的网络设置仍需核对。</p>}
        {needsKernel && (
          <p>
            {snapshot?.profile
              ? "请先启动 Clash Meta 内核。"
              : "请先导入订阅并启动 Clash Meta 内核。"}
          </p>
        )}
        {pending && (state === "off" || recovering) && (
          <p>若 macOS 打开安装器，请以管理员身份完成辅助服务安装，再重试。</p>
        )}
      </div>
      {recovering && (
        <button
          className="button network-recovery"
          type="button"
          aria-label={`重试恢复${name}`}
          aria-describedby={detail}
          disabled={!available || pending}
          onClick={() => void submit({ action, enabled: false })}
        >
          重试恢复
        </button>
      )}
    </section>
  );
}
