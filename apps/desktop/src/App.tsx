import { useRef, useState } from "react";
import "./App.css";
import { useBridgeResource } from "./bridge-resource";
import { PRODUCT_NAME } from "./copy";
import { Dns } from "./Dns";
import { Gateway } from "./Gateway";
import {
  type GatewayDraft,
  type GatewaySettings,
  gatewayApplyError,
  readGateway,
  updateGateway,
} from "./gateway-settings";
import { Logs } from "./Logs";
import { Outbound } from "./Outbound";
import { Overview } from "./Overview";
import { Rules } from "./Rules";
import type { RuleDraft } from "./routing-rules";
import { Subscriptions } from "./Subscriptions";
import { Tailscale } from "./Tailscale";
import { Feedback, Icon } from "./ui";
import {
  applyNetworkSwitch,
  type NetworkSwitchAction,
  type NetworkSwitchRequest,
  readTailscale,
  readWorkbench,
  readYamlFile,
  redactUrls,
  type SubmitWorkbench,
  setTailscaleExit,
  updateWorkbench,
  type WorkbenchRequest,
} from "./workbench";

const navigation = [
  { id: "overview", title: "概览" },
  { id: "subscriptions", title: "订阅" },
  { id: "rules", title: "规则" },
  { id: "outbound", title: "出站" },
  { id: "dns", title: "DNS" },
  { id: "logs", title: "日志" },
  { id: "gateway", title: "网关" },
  { id: "tailscale", title: "Tailscale" },
] as const;

type Section = (typeof navigation)[number]["id"];

const actions = {
  importFile: { label: "导入文件", success: "已导入 YAML 文件。" },
  importUrl: { label: "导入地址", success: "已导入订阅地址。" },
  refresh: { label: "刷新订阅", success: "订阅已刷新。" },
  start: { label: "启动代理", success: "代理已启动。" },
  stop: { label: "停止代理", success: "代理已停止。" },
  saveRules: { label: "保存规则", success: "规则已保存。" },
  saveUserRules: { label: "保存自定义规则", success: "自定义规则已保存。" },
  resetRules: { label: "恢复订阅规则", success: "已恢复订阅规则。" },
  saveDns: { label: "保存 DNS", success: "已保存自定义 DNS。" },
  useProfileDns: { label: "恢复原有 DNS", success: "已恢复原有 DNS。" },
  useCustomDns: { label: "切换 DNS", success: "已切换到保存的自定义 DNS。" },
  setMode: { label: "切换模式", success: "路由模式已切换。" },
  selectProxy: { label: "切换节点", success: "策略组节点已切换。" },
} satisfies Record<
  Exclude<WorkbenchRequest, NetworkSwitchRequest>["action"],
  { label: string; success: string }
>;

export function App() {
  const [section, setSection] = useState<Section>("overview");
  const [ruleDraft, setRuleDraft] = useState<RuleDraft | null>(null);
  const [pendingSwitch, setPendingSwitch] =
    useState<NetworkSwitchAction | null>(null);
  const [gatewayDraft, setGatewayDraft] = useState<GatewayDraft | null>(null);
  const main = useRef<HTMLElement>(null);
  const isTailscale = section === "tailscale";
  const isGateway = section === "gateway";
  const workbench = useBridgeResource(readWorkbench);
  const gateway = useBridgeResource(readGateway, isGateway);
  const gatewayUsesTailscale =
    isGateway &&
    (gatewayDraft?.egress ?? gateway.state.data?.egress) === "tailscale";
  const tailscale = useBridgeResource(
    readTailscale,
    isTailscale || gatewayUsesTailscale,
  );
  const active = isGateway ? gateway : isTailscale ? tailscale : workbench;
  const { data: snapshot, error, busy } = workbench.state;
  const available =
    snapshot !== null &&
    error === null &&
    busy === null &&
    pendingSwitch === null;
  const status = error
    ? "连接已中断"
    : snapshot
      ? "工作台已连接"
      : "正在连接工作台";
  const title = navigation.find((item) => item.id === section)?.title;

  function navigate(next: Section) {
    setSection(next);
    main.current?.scrollTo({ top: 0 });
    window.scrollTo({ top: 0 });
    main.current?.focus({ preventScroll: true });
  }

  const submit: SubmitWorkbench = (operation) => {
    if (
      operation.action === "setSystemProxy" ||
      operation.action === "setTun"
    ) {
      setPendingSwitch(operation.action);
      return applyNetworkSwitch(workbench.resource, operation).finally(() =>
        setPendingSwitch(null),
      );
    }
    return workbench.resource.mutate({
      ...actions[operation.action],
      request: async () => {
        if (operation.action === "importFile") {
          const yaml = await readYamlFile(operation.file);
          return updateWorkbench({
            action: "importFile",
            name: operation.file.name,
            yaml,
          });
        }
        return updateWorkbench(operation);
      },
      failure:
        operation.action === "importUrl"
          ? "订阅导入失败。请检查地址、网络和远端 YAML 后重试。"
          : undefined,
    });
  };

  function applyExit(ip: string | null) {
    return tailscale.resource.mutate({
      label: "应用 Tailscale 出口",
      request: () => setTailscaleExit(ip),
      success: ip
        ? "已更新这台 Mac 的 Tailscale 出口。"
        : "已停用这台 Mac 的 Tailscale 出口。",
      check: (data) =>
        data.state === "connected" && data.currentExit === ip
          ? null
          : data.message || "未能应用出口。请检查 Tailscale 状态后重试。",
    });
  }

  async function applyGateway(settings: GatewaySettings) {
    const cleanup = !settings.enabled && gateway.state.data?.recoveryRequired;
    const action = settings.enabled ? "启用" : "关闭";
    const applied = await gateway.resource.mutate({
      label: cleanup ? "重试清理" : `${action}网关`,
      request: () => updateGateway(settings),
      success: cleanup ? "网关资源已清理。" : `网关已${action}。`,
      check: (data) => gatewayApplyError(data, settings),
    });
    if (!applied) {
      void gateway.resource.read();
    }
    return applied;
  }

  function refreshStatus() {
    void active.resource.read();
    if (gatewayUsesTailscale) {
      void tailscale.resource.read();
    }
  }

  const onImport = () => navigate("subscriptions");

  return (
    <div className="workbench">
      <a className="skip-link" href="#main-content">
        跳到内容
      </a>
      <aside className="sidebar">
        <div className="brand">
          <div className="brand-mark" aria-hidden="true">
            <span />
          </div>
          <div className="brand-text">
            <strong>{PRODUCT_NAME}</strong>
            <span>网络工作台</span>
          </div>
        </div>

        <nav className="navigation" aria-label="工作台页面">
          {navigation.map((item) => (
            <button
              key={item.id}
              type="button"
              aria-current={item.id === section ? "page" : undefined}
              onClick={() => navigate(item.id)}
            >
              <Icon name={item.id} />
              {item.title}
            </button>
          ))}
        </nav>

        <div className="sidebar-status" role="status">
          <span
            className={`status-dot ${error ? "status-dot--error" : snapshot ? "status-dot--ready" : ""}`}
          />
          {status}
        </div>
      </aside>

      <main className="main" id="main-content" tabIndex={-1} ref={main}>
        <div className="content">
          <header className="page-header">
            <h1>{title}</h1>
            {(isTailscale || isGateway) && !active.state.error && (
              <button
                className="button"
                type="button"
                disabled={active.state.reading || active.state.busy !== null}
                onClick={refreshStatus}
              >
                <Icon name="refresh" />
                刷新状态
              </button>
            )}
            <div className="operation-status" role="status">
              {active.state.busy && (
                <>
                  <span className="spinner" aria-hidden="true" />
                  正在{active.state.busy}…
                </>
              )}
            </div>
          </header>

          {active.state.error && (
            <div className="notice notice--connection">
              <div role="status">
                <strong>
                  {isGateway
                    ? "无法读取网关状态"
                    : isTailscale
                      ? "无法读取 Tailscale 状态"
                      : "无法连接工作台"}
                </strong>
                <p>
                  {active.state.data && "正在显示上次读取的状态。"}
                  {active.state.error}
                </p>
              </div>
              <button
                className="button"
                type="button"
                disabled={active.state.reading}
                onClick={refreshStatus}
              >
                <Icon name="refresh" />
                {active.state.reading ? "正在重连…" : "重新连接"}
              </button>
            </div>
          )}
          <Feedback
            notice={active.state.notice}
            lastError={
              active === workbench && snapshot?.lastError
                ? redactUrls(snapshot.lastError)
                : null
            }
            dismiss={active.resource.dismissNotice}
          />

          {section === "overview" && (
            <Overview
              snapshot={snapshot}
              available={available}
              connectionError={error !== null}
              busy={busy}
              pendingSwitch={pendingSwitch}
              submit={submit}
              onImport={onImport}
              onOutbound={() => navigate("outbound")}
            />
          )}
          {section === "subscriptions" && (
            <Subscriptions
              snapshot={snapshot}
              available={available}
              busy={busy}
              submit={submit}
            />
          )}
          {section === "rules" && (
            <Rules
              snapshot={snapshot}
              draft={ruleDraft}
              setDraft={setRuleDraft}
              available={available}
              busy={busy}
              submit={submit}
              onImport={onImport}
            />
          )}
          {section === "outbound" && (
            <Outbound
              snapshot={snapshot}
              available={available}
              submit={submit}
              onImport={onImport}
            />
          )}
          <div hidden={section !== "dns"}>
            <Dns
              view={snapshot?.dns ?? null}
              snapshotReady={snapshot !== null}
              available={available}
              busy={busy}
              submit={submit}
              onImport={onImport}
            />
          </div>
          {section === "logs" && <Logs logs={snapshot?.logs ?? null} />}
          {isGateway && (
            <Gateway
              status={gateway.state.data}
              draft={gatewayDraft}
              setDraft={setGatewayDraft}
              available={gateway.state.error === null}
              busy={gateway.state.busy !== null}
              tailscaleStatus={
                tailscale.state.error === null && tailscale.state.busy === null
                  ? tailscale.state.data
                  : null
              }
              onTailscale={() => navigate("tailscale")}
              apply={applyGateway}
            />
          )}
          {isTailscale && (
            <Tailscale
              status={tailscale.state.data}
              available={
                tailscale.state.error === null && tailscale.state.busy === null
              }
              busy={tailscale.state.busy !== null}
              apply={applyExit}
            />
          )}
        </div>
      </main>
    </div>
  );
}
