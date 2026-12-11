import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import { Dns } from "./Dns";
import {
  createDnsDraft,
  type DnsConfig,
  type DnsDraft,
  type DnsView,
  parseDnsDraft,
  saveDnsDraft,
} from "./dns-settings";

const inherited: DnsConfig = {
  enabled: false,
  mode: "redir-host",
  ipv6: true,
  nameservers: [],
  bootstrapNameservers: [],
  proxyNameservers: [],
  directNameservers: [],
  fallbackNameservers: [],
  respectRules: false,
  directFollowPolicy: false,
  useHosts: true,
  useSystemHosts: true,
  fakeIpRange: "",
  fakeIpRange6: "",
  fakeIpFilterMode: "blacklist",
  fakeIpFilter: [],
  policies: [],
  hosts: [],
};

const subscription: DnsView = {
  source: "subscription",
  inherited,
  custom: null,
};

const custom: DnsConfig = {
  ...inherited,
  mode: "fake-ip",
  bootstrapNameservers: ["system"],
  proxyNameservers: ["tls://proxy.example"],
  fakeIpRange6: "fd00::1/64",
};

describe("DNS drafts", () => {
  it("fills defaults on first edit without changing the inherited configuration", () => {
    const draft = createDnsDraft(subscription);

    expect(draft).toMatchObject({
      enabled: true,
      nameservers: "system",
      bootstrapNameservers: "system",
      mode: "redir-host",
      ipv6: true,
      fakeIpRange: "198.18.0.1/16",
    });
    expect(subscription.inherited).toMatchObject({
      enabled: false,
      nameservers: [],
      bootstrapNameservers: [],
      fakeIpRange: "",
    });
  });

  it("uses existing inherited addresses and range before filling defaults", () => {
    const draft = createDnsDraft({
      ...subscription,
      inherited: {
        ...inherited,
        nameservers: ["tls://dns.example"],
        bootstrapNameservers: ["192.0.2.53"],
        fakeIpRange: "198.19.0.1/16",
      },
    });

    expect(draft).toMatchObject({
      nameservers: "tls://dns.example",
      bootstrapNameservers: "192.0.2.53",
      fakeIpRange: "198.19.0.1/16",
    });
  });

  it("opens the retained custom values even when following the profile again", () => {
    const draft = createDnsDraft({ ...subscription, custom });

    expect(draft.enabled).toBe(false);
    expect(draft.nameservers).toBe("");
    expect(draft.fakeIpRange).toBe("");
    expect(parseDnsDraft(draft)).toEqual({ config: custom, error: null });
  });

  it("preserves resolver query strings, tags, and the order of both mapping lists", () => {
    const draft: DnsDraft = {
      ...createDnsDraft(subscription),
      mode: "fake-ip",
      nameservers:
        " https://dns.example/dns-query?a=1&b=2#DIRECT\r\n \rsystem\n",
      bootstrapNameservers: "192.0.2.53\nsystem",
      proxyNameservers: "tls://dns.example#RESOLVE",
      directNameservers: "quic://dns.example",
      fallbackNameservers: "tcp://192.0.2.53",
      respectRules: true,
      directFollowPolicy: true,
      useHosts: false,
      useSystemHosts: false,
      fakeIpRange: " 198.19.0.1/16 ",
      fakeIpRange6: " fd00::1/64 ",
      fakeIpFilterMode: "rule",
      fakeIpFilter: " DOMAIN-SUFFIX,example.com,real-ip\nMATCH,fake-ip\n",
      policies: [
        { id: 4, domain: " +.example.com ", values: "system\n192.0.2.53" },
        { id: 7, domain: "", values: "\n" },
        { id: 8, domain: "geosite:cn", values: "tls://dns.example#DIRECT" },
      ],
      hosts: [
        { id: 5, domain: "+.example.com", values: "192.0.2.80\n2001:db8::1" },
        { id: 6, domain: "alias.example", values: "target.example" },
      ],
    };

    expect(parseDnsDraft(draft)).toEqual({
      error: null,
      config: {
        enabled: true,
        mode: "fake-ip",
        ipv6: true,
        nameservers: ["https://dns.example/dns-query?a=1&b=2#DIRECT", "system"],
        bootstrapNameservers: ["192.0.2.53", "system"],
        proxyNameservers: ["tls://dns.example#RESOLVE"],
        directNameservers: ["quic://dns.example"],
        fallbackNameservers: ["tcp://192.0.2.53"],
        respectRules: true,
        directFollowPolicy: true,
        useHosts: false,
        useSystemHosts: false,
        fakeIpRange: "198.19.0.1/16",
        fakeIpRange6: "fd00::1/64",
        fakeIpFilterMode: "rule",
        fakeIpFilter: ["DOMAIN-SUFFIX,example.com,real-ip", "MATCH,fake-ip"],
        policies: [
          { domain: "+.example.com", values: ["system", "192.0.2.53"] },
          { domain: "geosite:cn", values: ["tls://dns.example#DIRECT"] },
        ],
        hosts: [
          { domain: "+.example.com", values: ["192.0.2.80", "2001:db8::1"] },
          { domain: "alias.example", values: ["target.example"] },
        ],
      },
    });
  });

  it.each<[Partial<DnsDraft>, string]>([
    [{ nameservers: " \n" }, "主 DNS"],
    [{ enabled: false, bootstrapNameservers: "" }, "引导 DNS"],
    [{ respectRules: true, proxyNameservers: "" }, "代理节点 DNS"],
    [
      { policies: [{ id: 0, domain: "+.example.com", values: "" }] },
      "域名策略第 1 条需要填写域名和值",
    ],
    [
      { hosts: [{ id: 0, domain: "", values: "192.0.2.80" }] },
      "Hosts第 1 条需要填写域名和值",
    ],
    [
      {
        policies: [
          { id: 0, domain: " +.example.com", values: "system" },
          { id: 1, domain: "+.example.com ", values: "192.0.2.53" },
        ],
      },
      "域名策略第 2 条的域名重复",
    ],
  ])("validates required data for %j", (patch, message) => {
    const result = parseDnsDraft({ ...createDnsDraft(subscription), ...patch });
    expect(result.config).toBeNull();
    expect(result.error).toContain(message);
  });

  it("retains the exact draft after a failed save and clears it after success", async () => {
    const draft = createDnsDraft({ ...subscription, custom });
    const submit = vi.fn().mockResolvedValueOnce(false).mockResolvedValue(true);

    expect(await saveDnsDraft(draft, submit)).toBe(draft);
    expect(await saveDnsDraft(draft, submit)).toBeNull();
    expect(submit).toHaveBeenCalledTimes(2);
    expect(submit).toHaveBeenNthCalledWith(1, {
      action: "saveDns",
      config: custom,
    });
    expect(submit).toHaveBeenNthCalledWith(2, {
      action: "saveDns",
      config: custom,
    });
  });

  it("keeps an invalid draft without submitting it", async () => {
    const draft = { ...createDnsDraft(subscription), nameservers: "" };
    const submit = vi.fn();

    expect(await saveDnsDraft(draft, submit)).toBe(draft);
    expect(submit).not.toHaveBeenCalled();
  });
});

function renderDns(
  view: DnsView | null,
  snapshotReady = true,
  busy: string | null = null,
) {
  return renderToStaticMarkup(
    createElement(Dns, {
      view,
      snapshotReady,
      available: busy === null,
      busy,
      submit: async () => true,
      onImport: () => {},
    }),
  );
}

describe("DNS screen", () => {
  it("offers DNS-specific import help after sync", () => {
    expect(renderDns(null, false)).toContain("正在读取 DNS 设置");
    expect(renderDns(null, false)).not.toContain("导入订阅");
    expect(renderDns(null)).toContain("即可查看继承的 DNS");
    expect(renderDns(null)).toMatch(/<button[^>]*>导入订阅<\/button>/);
  });

  it("shows inherited subscription DNS with a local edit action and no inputs", () => {
    const markup = renderDns({
      ...subscription,
      inherited: { ...inherited, nameservers: ["tls://inherited.example"] },
    });

    expect(markup).toContain("订阅配置");
    expect(markup).toContain("Clash Meta 内核");
    expect(markup).toContain("tls://inherited.example");
    expect(markup).toContain("新建自定义 DNS");
    expect(markup).not.toMatch(/<(input|select|textarea)\b/);
  });

  it("preserves an imported normal mode when editing resolver addresses", () => {
    const view: DnsView = {
      ...subscription,
      inherited: { ...inherited, mode: "normal" },
    };
    expect(renderDns(view)).toContain("普通解析（normal）");
    const result = parseDnsDraft({
      ...createDnsDraft(view),
      nameservers: "192.0.2.53",
    });
    expect(result.config?.mode).toBe("normal");
  });

  it("shows legacy overlay values while offering to edit retained custom DNS", () => {
    const markup = renderDns({ ...subscription, source: "overlay", custom });

    expect(markup).toContain("已有本地覆盖");
    expect(markup).toContain("编辑自定义 DNS");
    expect(markup).toMatch(/<button[^>]*>使用已保存的 DNS<\/button>/);
    expect(markup).not.toContain("tls://proxy.example");
    expect(markup).not.toContain("恢复原有 DNS");
  });

  it("shows custom as the source even with its resolver switched off", () => {
    const markup = renderDns({ ...subscription, source: "custom", custom });

    expect(markup).toContain("自定义配置");
    expect(markup).toContain("<dd>关闭</dd>");
    expect(markup).toContain("tls://proxy.example");
    expect(markup).toContain("查看继承配置");
    expect(markup).toMatch(/<button[^>]*>恢复原有 DNS<\/button>/);
  });

  it("disables restoring and opening the editor during an operation", () => {
    const markup = renderDns(
      { ...subscription, source: "custom", custom },
      true,
      "刷新订阅",
    );

    expect(markup).toMatch(/<button[^>]*disabled[^>]*>恢复原有 DNS<\/button>/);
    expect(markup).toMatch(
      /<button[^>]*disabled[^>]*>编辑自定义 DNS<\/button>/,
    );
  });
});
