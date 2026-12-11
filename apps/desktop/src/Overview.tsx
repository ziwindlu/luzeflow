import { useRef, useState } from "react";
import { KERNEL_ENGINE } from "./copy";
import { NetworkSwitch } from "./NetworkSwitch";
import { Badge, Icon } from "./ui";
import {
  MODE_LABELS,
  type NetworkSwitchAction,
  redactUrls,
  type Snapshot,
  type SubmitWorkbench,
} from "./workbench";

function ProxyAddress({ snapshot }: { snapshot: Snapshot | null }) {
  const address = snapshot ? `127.0.0.1:${snapshot.mixedPort}` : "";
  const addressInput = useRef<HTMLInputElement>(null);
  const [feedback, setFeedback] = useState<{
    address: string;
    copied: boolean;
  } | null>(null);
  const currentFeedback = feedback?.address === address ? feedback : null;

  async function copyAddress() {
    if (navigator.clipboard) {
      try {
        await navigator.clipboard.writeText(address);
        setFeedback({ address, copied: true });
        return;
      } catch {
        addressInput.current?.select();
      }
    }

    addressInput.current?.focus();
    addressInput.current?.select();
    let copied = false;
    try {
      copied = document.execCommand("copy");
    } catch {
      copied = false;
    }
    setFeedback({ address, copied });
  }

  return (
    <section className="panel address-panel" aria-labelledby="address-heading">
      <div>
        <h2 id="address-heading">本地代理地址</h2>
        <p>HTTP / SOCKS5{snapshot && !snapshot.running && " · 启动后可用"}</p>
      </div>
      <div className="address-actions">
        <input
          ref={addressInput}
          className="address-value"
          aria-label="本地代理地址"
          value={address}
          placeholder="未读取"
          readOnly
          onFocus={(event) => event.currentTarget.select()}
        />
        <button
          type="button"
          className="button button--quiet"
          disabled={!address}
          onClick={() => void copyAddress()}
        >
          <Icon name="copy" />
          {currentFeedback?.copied ? "已复制" : "复制地址"}
        </button>
        <span className="sr-only" role="status">
          {currentFeedback?.copied && "已复制本地代理地址。"}
        </span>
      </div>
      {currentFeedback && !currentFeedback.copied && (
        <p className="address-help" role="status">
          地址已选中，请按 ⌘C 复制。
        </p>
      )}
    </section>
  );
}

export function Overview({
  snapshot,
  available,
  connectionError,
  busy,
  pendingSwitch,
  submit,
  onImport,
  onOutbound,
}: {
  snapshot: Snapshot | null;
  available: boolean;
  connectionError: boolean;
  busy: string | null;
  pendingSwitch: NetworkSwitchAction | null;
  submit: SubmitWorkbench;
  onImport: () => void;
  onOutbound: () => void;
}) {
  const profile = snapshot?.profile;
  const running = snapshot?.running ?? false;
  const action = running ? "stop" : "start";
  let title = "正在读取代理状态";
  let description = "正在连接本地工作台。";
  if (snapshot) {
    if (running) {
      title = "代理运行中";
      description = "应用可通过本地代理地址连接。";
    } else if (profile) {
      title = "代理已停止";
      description = "启动后即可使用本地代理地址。";
    } else {
      title = "尚未导入订阅";
      description = "导入 Clash YAML 文件或订阅地址后即可启动。";
    }
  } else if (connectionError) {
    title = "代理状态不可用";
    description = "重新连接工作台后即可读取状态。";
  }

  return (
    <div className="page-stack">
      <section className="service-panel" aria-labelledby="proxy-heading">
        <div className="service-main">
          <div className="service-icon">
            <Icon name="power" />
          </div>
          <div className="service-copy">
            <p className="eyebrow">{KERNEL_ENGINE}</p>
            <h2 id="proxy-heading">{title}</h2>
            <p>{description}</p>
          </div>
        </div>
        <div className="service-actions">
          {snapshot && !profile && !running && (
            <button
              className="button button--primary"
              type="button"
              onClick={onImport}
            >
              导入订阅
            </button>
          )}
          <button
            className={`button ${profile && !running ? "button--primary" : ""}`}
            type="button"
            disabled={!available || (!running && !profile)}
            onClick={() => void submit({ action })}
          >
            {busy === "启动代理" && "正在启动…"}
            {busy === "停止代理" && "正在停止…"}
            {busy !== "启动代理" &&
              busy !== "停止代理" &&
              (running ? "停止代理" : "启动代理")}
          </button>
        </div>
      </section>

      <ProxyAddress snapshot={snapshot} />

      <div className="panel-grid">
        {(["setSystemProxy", "setTun"] as const).map((action) => (
          <NetworkSwitch
            key={action}
            action={action}
            snapshot={connectionError ? null : snapshot}
            available={available}
            pending={pendingSwitch === action}
            submit={submit}
          />
        ))}
      </div>

      <div className="panel-grid">
        <section
          className="panel summary-panel"
          aria-labelledby="current-profile"
        >
          <div className="panel-heading">
            <h2 id="current-profile">当前订阅</h2>
            {profile && (
              <Badge text={profile.kind === "file" ? "本地文件" : "订阅地址"} />
            )}
          </div>
          <p className="summary-value">
            {profile ? redactUrls(profile.name) : snapshot ? "暂无订阅" : "—"}
          </p>
          <button className="text-button" type="button" onClick={onImport}>
            管理订阅 <Icon name="arrow" />
          </button>
        </section>
        <section
          className="panel summary-panel"
          aria-labelledby="current-routing"
        >
          <div className="panel-heading">
            <h2 id="current-routing">出站配置</h2>
            {profile && snapshot && (
              <Badge text={`${MODE_LABELS[snapshot.mode]}模式`} />
            )}
          </div>
          <p className="summary-value">
            {profile && snapshot
              ? `${snapshot.proxyCount} 个节点 · ${snapshot.groups.length} 个策略组`
              : snapshot
                ? "等待导入订阅"
                : "—"}
          </p>
          <button className="text-button" type="button" onClick={onOutbound}>
            管理出站 <Icon name="arrow" />
          </button>
        </section>
      </div>
    </div>
  );
}
