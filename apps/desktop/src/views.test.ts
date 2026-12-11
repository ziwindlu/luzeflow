import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { Overview } from "./Overview";
import { Rules } from "./Rules";
import { createRuleDraft, type RuleDraft } from "./routing-rules";
import { Tailscale } from "./Tailscale";
import type { NetworkSwitchAction, Snapshot } from "./workbench";

const snapshot: Snapshot = {
  profile: null,
  running: false,
  mixedPort: 7897,
  systemProxy: { state: "off", message: null },
  tun: { state: "off", message: null },
  mode: "rule",
  proxyCount: 0,
  groups: [],
  rules: [],
  userRules: [],
  subscriptionRules: [],
  rulesOverridden: false,
  dns: null,
  logs: [],
  lastError: null,
};

const navigate = () => {};
const submit = async () => false;
const profileSnapshot: Snapshot = {
  ...snapshot,
  profile: { name: "config.yaml", kind: "file", canRefresh: false },
  running: true,
  userRules: ["DOMAIN,custom.example,DIRECT", "MATCH,REJECT"],
  subscriptionRules: ["DOMAIN-SUFFIX,original.example,DIRECT"],
  rules: [
    "DOMAIN,custom.example,DIRECT",
    "MATCH,REJECT",
    "DOMAIN-SUFFIX,original.example,DIRECT",
  ],
};

function renderOverview(
  current: Snapshot | null,
  pendingSwitch: NetworkSwitchAction | null = null,
  connectionError = false,
) {
  return renderToStaticMarkup(
    createElement(Overview, {
      snapshot: current,
      available: current !== null && !connectionError && pendingSwitch === null,
      connectionError,
      busy: null,
      pendingSwitch,
      submit,
      onImport: navigate,
      onOutbound: navigate,
    }),
  );
}

function switches(markup: string) {
  return markup.match(/<button\b[^>]*role="switch"[^>]*>/g) ?? [];
}

function renderRules(
  current = profileSnapshot,
  draft: RuleDraft | null = null,
) {
  return renderToStaticMarkup(
    createElement(Rules, {
      snapshot: current,
      draft,
      setDraft: navigate,
      available: true,
      busy: null,
      submit,
      onImport: navigate,
    }),
  );
}

describe("workbench views", () => {
  it("shows the import action and disables starting without a subscription", () => {
    const markup = renderOverview(snapshot);
    expect(markup).toContain("尚未导入订阅");
    expect(markup).toMatch(/<button[^>]*>导入订阅<\/button>/);
    expect(markup).toMatch(/<button[^>]*disabled[^>]*>启动代理<\/button>/);
    expect(markup).toContain("127.0.0.1:7897");
    expect(switches(markup)).toHaveLength(2);
    for (const control of switches(markup)) {
      expect(control).toContain('aria-checked="false"');
      expect(control).toContain("disabled");
    }
    expect(markup).toContain("请先导入订阅并启动 Clash Meta 内核");
  });

  it("exposes each switch's own confirmed state, reason and action in direct mode", () => {
    const markup = renderOverview({
      ...profileSnapshot,
      mode: "direct",
      systemProxy: { state: "on", message: null },
      tun: { state: "off", message: "与 Tailscale 的 DNS 设置冲突" },
    });
    const [proxy, tun] = switches(markup);
    expect(proxy).toContain('aria-labelledby="systemProxy-heading"');
    expect(proxy).toContain('aria-checked="true"');
    expect(tun).toContain('aria-labelledby="tun-heading"');
    expect(tun).toContain('aria-checked="false"');
    expect(proxy).not.toContain("disabled");
    expect(tun).not.toContain("disabled");
    expect(markup).toContain("与 Tailscale 的 DNS 设置冲突");
    expect(markup).not.toContain("安装器");
  });

  it("marks only the requested switch pending and waits for confirmed activation", () => {
    const markup = renderOverview(profileSnapshot, "setTun");
    expect(markup).toMatch(/id="systemProxy-status"[^>]*><span[^>]*>已关闭/);
    expect(markup).toMatch(/id="tun-status"[^>]*><span[^>]*>处理中/);
    expect(switches(markup)[1]).toContain('aria-checked="false"');
    expect(markup).not.toContain("已开启");
    expect(markup).toContain("安装器");
  });

  it.each([
    ["systemProxy", "系统代理"],
    ["tun", "增强模式（TUN）"],
  ] as const)("offers %s recovery with a stopped kernel", (field, name) => {
    const markup = renderOverview({
      ...snapshot,
      [field]: { state: "recoveryRequired", message: "上次恢复尚未通过核对" },
    });
    expect(markup).toContain("待恢复");
    expect(markup).toContain("上次恢复尚未通过核对");
    expect(markup).toContain(`aria-label="重试恢复${name}"`);
    expect(markup).toMatch(/<button\b(?![^>]*disabled)[^>]*>重试恢复</);
  });

  it("marks both switches unconfirmed when the last snapshot is stale", () => {
    const markup = renderOverview(
      { ...profileSnapshot, tun: { state: "on", message: null } },
      null,
      true,
    );
    expect(markup.match(/状态待确认/g)).toHaveLength(2);
    expect(markup).not.toContain("已开启");
    expect(markup).not.toContain("已关闭");
  });

  it("shows ordered editable custom rules separately from original subscription lines", () => {
    const markup = renderRules();
    expect(markup).toContain("自定义规则");
    expect(markup).toContain("订阅规则");
    expect(markup).toMatch(/从上到下/);
    expect(markup.indexOf("custom.example")).toBeLessThan(
      markup.indexOf("MATCH,REJECT"),
    );
    expect(markup.indexOf("MATCH,REJECT")).toBeLessThan(
      markup.indexOf("DOMAIN-SUFFIX,original.example,DIRECT"),
    );
    expect(markup).toContain("编辑第 1 条规则");
    expect(markup).not.toContain("编辑第 3 条规则");
    expect(markup).not.toContain("旧版整组覆盖");
  });

  it("offers a simple suffix form with direct and the current policy groups", () => {
    const markup = renderRules(
      {
        ...profileSnapshot,
        groups: [
          {
            name: "自动选择",
            kind: "url-test",
            selected: null,
            options: [],
            selectable: false,
          },
        ],
      },
      createRuleDraft(profileSnapshot.userRules, ["DIRECT", "REJECT"]),
    );
    expect(markup).toMatch(/<option[^>]*selected[^>]*>域名后缀<\/option>/);
    expect(markup).toMatch(/<option[^>]*selected[^>]*>直连<\/option>/);
    expect(markup).toContain(">拒绝</option>");
    expect(markup).toContain(">自动选择</option>");
    expect(markup).toContain("改用 Clash 输入");
  });

  it("renders a stale draft alongside the latest saved rules and blocks saving", () => {
    const markup = renderRules(profileSnapshot, {
      index: 0,
      input: { kind: "clash", text: "MATCH,PROXY" },
      expectedRules: ["MATCH,DIRECT"],
    });
    expect(markup).toMatch(/<textarea[^>]*>MATCH,PROXY<\/textarea>/);
    expect(markup).toContain("已保存的自定义规则发生变化");
    expect(markup).toContain("custom.example");
    expect(markup).toMatch(/<button[^>]*disabled[^>]*>保存规则<\/button>/);
  });

  it("limits each subscription page and keeps a search field available", () => {
    const subscriptionRules = Array.from(
      { length: 150 },
      (_, index) => `DOMAIN,entry${index}.example,DIRECT`,
    );
    const markup = renderRules({
      ...profileSnapshot,
      subscriptionRules,
      rules: [...profileSnapshot.userRules, ...subscriptionRules],
    });
    expect(markup).toContain("搜索订阅规则");
    expect(markup).toContain("DOMAIN,entry0.example,DIRECT");
    expect(markup).not.toContain("DOMAIN,entry149.example,DIRECT");
    expect(markup).toContain("下一页");
  });

  it("makes even an empty legacy replacement explicit and asks before restoring", () => {
    const markup = renderRules({
      ...profileSnapshot,
      rules: profileSnapshot.userRules,
      rulesOverridden: true,
    });
    expect(markup).toContain("旧版整组覆盖");
    expect(markup).toContain("旧版覆盖列表为空");
    expect(markup).toContain("订阅规则暂不参与匹配");
    expect(markup).toContain("恢复订阅规则");
    expect(markup).not.toContain("确认恢复");
    expect(markup).toContain("DOMAIN-SUFFIX,original.example,DIRECT");
  });

  it("shows only the legacy portion in the copyable read-only field", () => {
    const markup = renderRules({
      ...profileSnapshot,
      rules: [...profileSnapshot.userRules, "GEOSITE,example,REJECT"],
      rulesOverridden: true,
    });
    expect(markup).toMatch(
      /<textarea[^>]*readOnly[^>]*>GEOSITE,example,REJECT<\/textarea>/i,
    );
    expect(markup).toContain("复制旧版规则");
  });

  it.each(["global", "direct"] as const)(
    "explains rule matching when the current mode is %s",
    (mode) => {
      const markup = renderRules({ ...profileSnapshot, mode });
      expect(markup).toContain(
        `当前为${mode === "global" ? "全局" : "直连"}模式`,
      );
      expect(markup).toContain("仅在规则模式下匹配");
    },
  );

  it("explains that a stopped kernel is not matching rules", () => {
    expect(renderRules({ ...profileSnapshot, running: false })).toContain(
      "启动代理后按规则顺序匹配",
    );
  });

  it("shows the Mac-wide scope and disables applying a missing change or choosing an offline node", () => {
    const markup = renderToStaticMarkup(
      createElement(Tailscale, {
        status: {
          state: "connected",
          ips: ["100.64.0.1"],
          exits: [{ name: "备用节点", ip: "100.64.0.2", online: false }],
          currentExit: null,
          message: null,
        },
        available: true,
        busy: false,
        apply: submit,
      }),
    );
    expect(markup).toContain("这台 Mac 的系统网络流量");
    expect(markup).toMatch(
      /<option[^>]*disabled[^>]*>备用节点[^<]*离线<\/option>/,
    );
    expect(markup).toMatch(/<button[^>]*disabled[^>]*>应用到此 Mac<\/button>/);
  });
});
