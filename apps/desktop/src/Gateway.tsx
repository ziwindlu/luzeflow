import { GATEWAY_SUBNET } from "./copy";
import {
  GATEWAY_EGRESS_LABELS,
  type GatewayDraft,
  type GatewaySettings,
  type GatewayStatus,
  gatewayConfigMatches,
  gatewayDraftFromStatus,
  gatewayStopSettings,
  validateGatewayDraft,
} from "./gateway-settings";
import { Badge, Icon } from "./ui";
import { redactUrls, type TailscaleStatus } from "./workbench";

function GatewayStatusPanel({ status }: { status: GatewayStatus | null }) {
  const message =
    status?.message ||
    (status?.recoveryRequired ? "网关资源尚待清理，请重试清理。" : null);
  return (
    <section className="panel" aria-labelledby="gateway-status-heading">
      <div className="panel-heading">
        <h2 id="gateway-status-heading">当前网关</h2>
        <Badge
          text={
            !status
              ? "状态待同步"
              : status.recoveryRequired
                ? "待清理"
                : status.enabled
                  ? "已启用"
                  : "已关闭"
          }
          tone={
            status?.recoveryRequired
              ? "warn"
              : status?.enabled
                ? "good"
                : "neutral"
          }
        />
        {status && (
          <Badge
            text={status.helperReady ? "网关助手已就绪" : "网关助手未就绪"}
            tone={status.helperReady ? "good" : "warn"}
          />
        )}
      </div>
      {status && !status.helperReady && (
        <p>
          请检查本机网关助手的连接和签名。安装或更新时，在项目根目录运行{" "}
          <code className="technical">make preview-app</code>，再由管理员运行{" "}
          <code className="technical">sudo make gateway-install</code>{" "}
          安装网关助手。
        </p>
      )}
      {message && (
        <p id="gateway-status-message" role="status">
          {redactUrls(message)}
        </p>
      )}
      {status && (
        <dl className="status-details">
          <div>
            <dt>已配置网卡</dt>
            <dd>
              <code>{status.interfaceName || "—"}</code>
              {status.vlanId !== null && <span> · VLAN {status.vlanId}</span>}
            </dd>
          </div>
          <div>
            <dt>运行接口</dt>
            <dd>
              <code>{status.activeInterface ?? "—"}</code>
            </dd>
          </div>
          <div>
            <dt>已配置出口</dt>
            <dd>{GATEWAY_EGRESS_LABELS[status.egress]}</dd>
          </div>
          <div>
            <dt>出站接口</dt>
            <dd>
              <code>{status.egressInterface ?? "—"}</code>
            </dd>
          </div>
          <div>
            <dt>隔离网段</dt>
            <dd>
              <code>{status.subnet}</code>
            </dd>
          </div>
          <div>
            <dt>客户端 DNS</dt>
            <dd>
              <code>{status.dnsServer}</code>
            </dd>
          </div>
        </dl>
      )}
    </section>
  );
}

export function Gateway({
  status,
  draft,
  setDraft,
  available,
  busy,
  tailscaleStatus,
  onTailscale,
  apply,
}: {
  status: GatewayStatus | null;
  draft: GatewayDraft | null;
  setDraft: (draft: GatewayDraft | null) => void;
  available: boolean;
  busy: boolean;
  tailscaleStatus: TailscaleStatus | null;
  onTailscale: () => void;
  apply: (settings: GatewaySettings) => Promise<boolean>;
}) {
  const form = draft ?? gatewayDraftFromStatus(status);
  const { candidates, hasInterface, validVlan, validDns, settings } =
    validateGatewayDraft(form, status?.interfaces ?? []);
  const currentExit =
    tailscaleStatus?.state === "connected"
      ? tailscaleStatus.exits.find(
          (exit) => exit.ip === tailscaleStatus.currentExit,
        )
      : undefined;
  const configured =
    status !== null &&
    settings !== null &&
    gatewayConfigMatches(status, settings);
  const canSubmit = available && !busy;
  const needsStop = status?.enabled || status?.recoveryRequired;
  const canEnable =
    canSubmit &&
    status?.helperReady &&
    !needsStop &&
    settings !== null &&
    (form.egress === "internet" || currentExit?.online === true);
  const canDisable = canSubmit && needsStop;
  const editingDisabled = busy || status === null;
  const isVlan = form.mode === "vlan";
  const interfaceInUse =
    (status?.enabled || status?.activeInterface) &&
    status.interfaceName === form.interfaceName &&
    isVlan === (status.vlanId !== null);
  const interfaceLost = Boolean(
    form.interfaceName && !hasInterface && !interfaceInUse,
  );
  const interfaceHint = interfaceLost
    ? "所选网卡已不可用，请重新选择。"
    : status && !interfaceInUse && candidates.length === 0
      ? isVlan
        ? "未发现支持 VLAN 的网卡。"
        : "未发现可用的专用网卡。"
      : null;

  async function enable() {
    if (!canEnable || !settings) {
      return;
    }
    setDraft(form);
    if (await apply(settings)) {
      setDraft(null);
    }
  }

  function disable() {
    if (!canDisable || !status) {
      return;
    }
    void apply(gatewayStopSettings(status));
  }

  return (
    <div className="page-stack">
      <GatewayStatusPanel status={status} />

      <section className="panel" aria-labelledby="gateway-config-heading">
        <div className="panel-heading">
          <h2 id="gateway-config-heading">网关配置</h2>
          {draft && !configured && <Badge text="草稿未应用" tone="warn" />}
        </div>
        <p>
          客户端通过 DHCP 在隔离网段{" "}
          <code className="technical">{GATEWAY_SUBNET}</code> 获取地址，地址池为{" "}
          <code className="technical">192.168.55.20–192.168.55.199</code>
          ，默认网关为 <code className="technical">192.168.55.1</code>。
        </p>
        <p>
          {isVlan
            ? "启用前，请在交换机上配置父口标签和下游端口 VLAN。"
            : "启用前，请用专用网卡直连下游设备，或接入隔离的交换机端口。"}
        </p>
        <div className="panel-grid gateway-fields">
          <div>
            <label className="field-label" htmlFor="gateway-mode">
              接入方式
            </label>
            <select
              id="gateway-mode"
              className="field"
              value={form.mode}
              disabled={editingDisabled}
              onChange={(event) =>
                setDraft({
                  ...form,
                  mode:
                    event.currentTarget.value === "vlan" ? "vlan" : "existing",
                  interfaceName: "",
                })
              }
            >
              <option value="existing">已有网卡</option>
              <option value="vlan">创建 VLAN</option>
            </select>
          </div>
          <div>
            <label className="field-label" htmlFor="gateway-interface">
              {isVlan ? "VLAN 父网卡" : "专用网卡"}
            </label>
            <select
              id="gateway-interface"
              className="field"
              value={form.interfaceName}
              disabled={editingDisabled || candidates.length === 0}
              aria-invalid={interfaceLost}
              aria-describedby={
                interfaceHint ? "gateway-interface-hint" : undefined
              }
              onChange={(event) =>
                setDraft({ ...form, interfaceName: event.currentTarget.value })
              }
            >
              <option value="" disabled>
                请选择网卡
              </option>
              {form.interfaceName && !hasInterface && (
                <option value={form.interfaceName} disabled>
                  {form.interfaceName} · {interfaceInUse ? "使用中" : "不可用"}
                </option>
              )}
              {candidates.map((network) => (
                <option key={network.name} value={network.name}>
                  {network.label && network.label !== network.name
                    ? `${network.label} · ${network.name}`
                    : network.name}
                </option>
              ))}
            </select>
            {interfaceHint && (
              <p
                id="gateway-interface-hint"
                className={interfaceLost ? "field-error" : "muted"}
              >
                {interfaceHint}
              </p>
            )}
          </div>
          {isVlan && (
            <div>
              <label className="field-label" htmlFor="gateway-vlan">
                VLAN ID
              </label>
              <input
                id="gateway-vlan"
                className="field technical"
                value={form.vlanId}
                inputMode="numeric"
                disabled={editingDisabled}
                aria-invalid={form.vlanId !== "" && !validVlan}
                aria-describedby={!validVlan ? "gateway-vlan-hint" : undefined}
                onChange={(event) =>
                  setDraft({ ...form, vlanId: event.currentTarget.value })
                }
              />
              {!validVlan && (
                <p
                  id="gateway-vlan-hint"
                  className={form.vlanId ? "field-error" : "muted"}
                >
                  请输入 1 至 4094 的整数。
                </p>
              )}
            </div>
          )}
          <div>
            <label className="field-label" htmlFor="gateway-dns">
              客户端 DNS（IPv4）
            </label>
            <input
              id="gateway-dns"
              className="field technical"
              value={form.dnsServer}
              inputMode="decimal"
              autoComplete="off"
              spellCheck={false}
              disabled={editingDisabled}
              aria-invalid={!validDns}
              aria-describedby={!validDns ? "gateway-dns-error" : undefined}
              onChange={(event) =>
                setDraft({ ...form, dnsServer: event.currentTarget.value })
              }
            />
            {!validDns && (
              <p id="gateway-dns-error" className="field-error">
                请输入客户端可通过网关访问的 IPv4 DNS 地址。
              </p>
            )}
          </div>
          <div>
            <label className="field-label" htmlFor="gateway-egress">
              网关出口
            </label>
            <select
              id="gateway-egress"
              className="field"
              value={form.egress}
              disabled={editingDisabled}
              aria-describedby={
                form.egress === "tailscale" ? "gateway-exit-status" : undefined
              }
              onChange={(event) =>
                setDraft({
                  ...form,
                  egress:
                    event.currentTarget.value === "tailscale"
                      ? "tailscale"
                      : "internet",
                })
              }
            >
              <option value="internet">{GATEWAY_EGRESS_LABELS.internet}</option>
              <option value="tailscale">
                {GATEWAY_EGRESS_LABELS.tailscale}
              </option>
            </select>
            {form.egress === "tailscale" && (
              <>
                <p id="gateway-exit-status" role="status">
                  {currentExit?.online
                    ? `本机在线出口节点为 ${redactUrls(currentExit.name)}。`
                    : currentExit
                      ? "当前出口节点已离线，请在 Tailscale 页面应用在线出口节点。"
                      : "请在 Tailscale 页面应用在线出口节点。"}
                </p>
                <button
                  className="text-button"
                  type="button"
                  onClick={onTailscale}
                >
                  前往 Tailscale <Icon name="arrow" />
                </button>
              </>
            )}
          </div>
        </div>
        {status?.enabled &&
          !status.recoveryRequired &&
          draft &&
          !configured && <p>先关闭网关，再启用草稿配置。</p>}
        <div className="button-row gateway-actions">
          {draft && !configured && (
            <button
              className="button button--quiet"
              type="button"
              disabled={editingDisabled}
              onClick={() => setDraft(null)}
            >
              放弃草稿
            </button>
          )}
          {needsStop ? (
            <button
              className="button"
              type="button"
              disabled={!canDisable}
              aria-describedby={
                status?.recoveryRequired ? "gateway-status-message" : undefined
              }
              onClick={disable}
            >
              {status?.recoveryRequired ? "重试清理" : "关闭网关"}
            </button>
          ) : (
            <button
              className="button button--primary"
              type="button"
              disabled={!canEnable}
              onClick={() => void enable()}
            >
              启用网关
            </button>
          )}
        </div>
      </section>
    </div>
  );
}
