import { invoke } from "@tauri-apps/api/core";
import { describe, expect, it, vi } from "vitest";
import { createBridgeResource } from "./bridge-resource";
import {
  applyNetworkSwitch,
  filterLogs,
  MAX_YAML_BYTES,
  parseRules,
  parseSubscriptionUrl,
  readTailscale,
  readWorkbench,
  readYamlFile,
  type Snapshot,
  setTailscaleExit,
  updateWorkbench,
  type WorkbenchOperation,
} from "./workbench";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(() => Promise.resolve()),
}));

describe("workbench IPC", () => {
  it("reads a snapshot with a null operation", async () => {
    await readWorkbench();
    expect(invoke).toHaveBeenLastCalledWith("workbench", { operation: null });
  });

  const operations: WorkbenchOperation[] = [
    { action: "importFile", name: "profile.yaml", yaml: "\uFEFFrules: []\r\n" },
    { action: "importUrl", url: "https://example.test/config?token=fixture" },
    { action: "refresh" },
    { action: "start" },
    { action: "stop" },
    {
      action: "saveRules",
      rules: ["DOMAIN,example.test,DIRECT", "MATCH,PROXY"],
    },
    {
      action: "saveUserRules",
      rules: ["DOMAIN,example.test,DIRECT", "MATCH,PROXY"],
      expectedRules: ["MATCH,PROXY"],
    },
    { action: "resetRules" },
    { action: "setMode", mode: "direct" },
    { action: "selectProxy", group: "代理", node: "出口 A" },
  ];

  it.each(operations)(
    "sends $action with its fields in operation",
    async (operation) => {
      await updateWorkbench(operation);
      expect(invoke).toHaveBeenLastCalledWith("workbench", { operation });
    },
  );

  it("uses separate commands for Tailscale reads, selection, and clearing", async () => {
    await readTailscale();
    expect(invoke).toHaveBeenLastCalledWith("tailscale_status");
    await setTailscaleExit("100.64.0.2");
    expect(invoke).toHaveBeenLastCalledWith("tailscale_set_exit", {
      ip: "100.64.0.2",
    });
    await setTailscaleExit(null);
    expect(invoke).toHaveBeenLastCalledWith("tailscale_set_exit", { ip: null });
  });
});

describe("network switch mutations", () => {
  const off = { state: "off", message: null } as const;
  const on = { state: "on", message: null } as const;
  const initial = {
    running: true,
    mode: "direct",
    systemProxy: on,
    tun: off,
  } satisfies Pick<Snapshot, "running" | "mode" | "systemProxy" | "tun">;

  it("checks TUN readback and retries recovery with enabled false after a kernel stop", async () => {
    const recovery = {
      ...initial,
      running: false,
      tun: { state: "recoveryRequired", message: "需恢复 DNS" },
    };
    const restored = { ...recovery, tun: off };
    vi.mocked(invoke)
      .mockResolvedValueOnce(initial)
      .mockResolvedValueOnce(recovery)
      .mockResolvedValueOnce(recovery)
      .mockResolvedValueOnce(restored);
    const resource = createBridgeResource(readWorkbench);
    await resource.read();
    const enable = { action: "setTun", enabled: true } as const;
    const applying = applyNetworkSwitch(resource, enable);
    expect(resource.getState().data).toEqual(initial);
    await expect(applying).resolves.toBe(false);
    expect(vi.mocked(invoke).mock.calls.slice(-2)).toEqual([
      ["workbench", { operation: enable }],
      ["workbench", { operation: null }],
    ]);
    expect(resource.getState()).toMatchObject({
      data: recovery,
      notice: { kind: "error", text: "需恢复 DNS" },
    });

    const restore = { action: "setTun", enabled: false } as const;
    await expect(applyNetworkSwitch(resource, restore)).resolves.toBe(true);
    expect(invoke).toHaveBeenLastCalledWith("workbench", {
      operation: restore,
    });
    expect(resource.getState()).toMatchObject({
      data: restored,
      notice: { kind: "success" },
    });
  });

  it("keeps the native Installer error and reads the workbench again before retry", async () => {
    const before = { ...initial, systemProxy: off };
    const error = "请在安装器中完成辅助服务安装，然后重试。";
    vi.mocked(invoke)
      .mockResolvedValueOnce(before)
      .mockRejectedValueOnce(error)
      .mockResolvedValueOnce({ ...before, tun: on })
      .mockResolvedValueOnce({ ...initial, tun: on });
    const resource = createBridgeResource(readWorkbench);
    await resource.read();
    const enable = { action: "setSystemProxy", enabled: true } as const;
    await expect(applyNetworkSwitch(resource, enable)).resolves.toBe(false);
    expect(vi.mocked(invoke).mock.calls.slice(-2)).toEqual([
      ["workbench", { operation: enable }],
      ["workbench", { operation: null }],
    ]);
    expect(resource.getState()).toMatchObject({
      data: { systemProxy: off, tun: on },
      notice: { kind: "error", text: error },
    });
    await expect(applyNetworkSwitch(resource, enable)).resolves.toBe(true);
    expect(resource.getState().data).toMatchObject({
      systemProxy: on,
      tun: on,
    });
  });
});

describe("subscription inputs", () => {
  it("retains BOM, CRLF, spacing, and multibyte names from valid UTF-8 YAML", async () => {
    const original = "\uFEFF# 订阅  \r\nrules:\r\n  - MATCH,直连\r\n";
    const file = new Blob([original]);
    const yaml = await readYamlFile(file);
    expect(new TextEncoder().encode(yaml)).toEqual(
      new TextEncoder().encode(original),
    );
  });

  it("rejects files above the limit before reading and accepts the exact limit", async () => {
    const arrayBuffer = vi.fn();
    await expect(
      readYamlFile({ size: MAX_YAML_BYTES + 1, arrayBuffer }),
    ).rejects.toThrow("8 MiB");
    expect(arrayBuffer).not.toHaveBeenCalled();
    const boundary = new Uint8Array(MAX_YAML_BYTES).fill(0x61);
    await expect(readYamlFile(new Blob([boundary]))).resolves.toHaveLength(
      MAX_YAML_BYTES,
    );
  });

  it("rejects invalid UTF-8 and empty content", async () => {
    await expect(
      readYamlFile(new Blob([new Uint8Array([0xc3, 0x28])])),
    ).rejects.toThrow("UTF-8");
    await expect(readYamlFile(new Blob(["\uFEFF\r\n"]))).rejects.toThrow(
      "为空",
    );
  });

  it("keeps an original HTTP(S) link after trimming surrounding whitespace", () => {
    const url = "https://example.test/config?token=fixture%2Bvalue";
    expect(parseSubscriptionUrl(`  ${url}\n`)).toBe(url);
    expect(parseSubscriptionUrl("https://")).toBeNull();
    expect(parseSubscriptionUrl("https://example.test/has space")).toBeNull();
    expect(parseSubscriptionUrl("file:///tmp/test.yaml")).toBeNull();
  });
});

describe("rules and logs", () => {
  it("drops blank lines and preserves rule order and comma-containing expressions", () => {
    const rules = [
      "DOMAIN-SUFFIX,example.test,DIRECT",
      "AND,((NETWORK,UDP),(DST-PORT,443)),REJECT",
      "IP-CIDR,192.0.2.0/24,DIRECT,no-resolve",
      "MATCH,PROXY",
    ];
    expect(parseRules(`  ${rules.join("\r\n\r\n")}\r\n`)).toEqual({
      rules,
      error: null,
    });
  });

  it("allows comma-bearing payloads, including empty parts inside regular expressions", () => {
    const rules = [
      "NOT,((NETWORK,UDP)),DIRECT",
      "OR,((DOMAIN,example.test),(NETWORK,UDP)),DIRECT",
      "SUB-RULE,(NETWORK,UDP),udp-rules",
      "DOMAIN-REGEX,^a,,b$,DIRECT",
      "PROCESS-NAME-REGEX,^app,,$,REJECT",
      "PROCESS-PATH-REGEX,^/tmp/a,,b$,DIRECT",
      "IP-CIDR6,2001:db8::/32,DIRECT,no-resolve",
    ];
    expect(parseRules(rules.join("\n"))).toEqual({ rules, error: null });
    expect(parseRules("DOMAIN-REGEX,^a,,b$,").error).toContain("第 1 行");
    expect(parseRules("NOT,,DIRECT").error).toContain("第 1 行");
  });

  it("validates the entire draft and reports the original line of an error", () => {
    expect(parseRules("DOMAIN,example.test,DIRECT\n\nIP-CIDR,,DIRECT")).toEqual(
      {
        rules: [],
        error: expect.stringContaining("第 3 行"),
      },
    );
    expect(parseRules("MATCH,DIRECT,EXTRA").error).not.toBeNull();
    expect(parseRules("\n")).toEqual({ rules: [], error: null });
  });

  it("filters by message and normalized level, sorts newest first, and hides links", () => {
    const logs = [
      { id: 1, time: 15, level: "WARNING", message: "连接重试" },
      { id: 2, time: 20, level: "INFO", message: "连接成功" },
      {
        id: 3,
        time: 30,
        level: "warn",
        message: "连接超时 https://example.test/?token=fixture",
      },
    ];
    const result = filterLogs(logs, " 连接 ", "warn");
    expect(result.map(({ id }) => id)).toEqual([3, 1]);
    expect(result[0].message).toBe("连接超时 〈地址已隐藏〉");
    expect(filterLogs(logs, "fixture", "")).toEqual([]);
    expect(logs.map(({ id }) => id)).toEqual([1, 2, 3]);
  });
});
