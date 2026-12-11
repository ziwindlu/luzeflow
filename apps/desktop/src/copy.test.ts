import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";
import { COPY, GATEWAY_SUBNET, PRODUCT_NAME, userVisibleText } from "./copy";

const srcDir = dirname(fileURLToPath(import.meta.url));

describe("desktop empty-state copy", () => {
  const text = userVisibleText();

  it("exposes the product name Luzeflow", () => {
    expect(PRODUCT_NAME).toBe("Luzeflow");
    expect(text).toContain("Luzeflow");
    expect(COPY.windowHeading).toBe("Luzeflow");
  });

  it("mentions Clash Meta", () => {
    expect(text).toContain("Clash Meta");
    expect(text).toContain("Clash Meta 内核");
  });

  it("mentions 授权 HTTPS 检视", () => {
    expect(text).toContain("授权 HTTPS 检视");
    expect(COPY.inspect.title).toBe("授权 HTTPS 检视");
  });

  it("does not mention mihomo", () => {
    expect(text).not.toMatch(/mihomo/i);
    const appSource = readFileSync(join(srcDir, "App.tsx"), "utf8");
    expect(appSource).not.toMatch(/mihomo/i);
  });

  it("shows gateway subnet 192.168.55.0/24", () => {
    expect(GATEWAY_SUBNET).toBe("192.168.55.0/24");
    expect(text).toContain("192.168.55.0/24");
  });

  it("mentions GPL-3.0-only and empty-state closed switches", () => {
    expect(text).toContain("GPL-3.0-only");
    expect(text).toContain("尚未导入订阅");
    expect(text).toContain("系统代理：关闭");
    expect(text).toContain("TUN：关闭");
    expect(text).toContain("127.0.0.1:9780");
  });
});
