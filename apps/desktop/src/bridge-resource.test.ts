import { describe, expect, it, vi } from "vitest";
import { createBridgeResource } from "./bridge-resource";

function deferred<Value>() {
  let resolve: (value: Value) => void;
  let reject: (reason: unknown) => void;
  const promise = new Promise<Value>((resolveValue, rejectReason) => {
    resolve = resolveValue;
    reject = rejectReason;
  });
  return {
    promise,
    resolve: (value: Value) => resolve(value),
    reject: (reason: unknown) => reject(reason),
  };
}

describe("bridge resource", () => {
  it.each(["success", "error"])(
    "discards a poll started before a successful write when the poll ends with %s",
    async (outcome) => {
      const delayed = deferred<string>();
      const request = deferred<string>();
      const reader = vi
        .fn<() => Promise<string>>()
        .mockResolvedValueOnce("before")
        .mockReturnValueOnce(delayed.promise)
        .mockResolvedValue("fresh");
      const resource = createBridgeResource(reader);
      await resource.read();
      const stalePoll = resource.read();
      const write = resource.mutate({
        label: "保存",
        request: () => request.promise,
        success: "已保存。",
      });

      await resource.read();
      expect(reader).toHaveBeenCalledTimes(2);
      expect(resource.getState().busy).toBe("保存");
      request.resolve("after");
      await expect(write).resolves.toBe(true);

      if (outcome === "success") {
        delayed.resolve("before");
      } else {
        delayed.reject("连接中断");
      }
      await stalePoll;
      expect(resource.getState()).toMatchObject({
        data: "after",
        error: null,
        busy: null,
      });
      await resource.read();
      expect(resource.getState().data).toBe("fresh");
    },
  );

  it("keeps the last readable snapshot and reconnects after a failed read", async () => {
    const reader = vi
      .fn<() => Promise<string>>()
      .mockResolvedValueOnce("cached")
      .mockRejectedValueOnce("连接中断")
      .mockResolvedValueOnce("current");
    const resource = createBridgeResource(reader);
    const onChange = vi.fn();
    const unsubscribe = resource.subscribe(onChange);
    await resource.read();
    await resource.read();
    expect(resource.getState()).toMatchObject({
      data: "cached",
      error: "连接中断",
    });
    const request = vi.fn();
    await expect(
      resource.mutate({ label: "保存", request, success: "已保存。" }),
    ).resolves.toBe(false);
    expect(request).not.toHaveBeenCalled();
    await resource.read();
    expect(resource.getState()).toMatchObject({ data: "current", error: null });
    expect(onChange).toHaveBeenCalled();
    unsubscribe();
  });

  it("releases the busy state after a failed write and allows a retry", async () => {
    const resource = createBridgeResource(async () => "cached");
    await resource.read();
    const mutation = {
      label: "同步",
      success: "已同步。",
      request: vi
        .fn<() => Promise<string>>()
        .mockRejectedValueOnce("地址失败 https://example.test/?token=fixture")
        .mockResolvedValueOnce("updated"),
    };
    await expect(resource.mutate(mutation)).resolves.toBe(false);
    expect(resource.getState()).toMatchObject({
      data: "cached",
      busy: null,
      notice: { kind: "error", text: "地址失败 〈地址已隐藏〉" },
    });
    await expect(resource.mutate(mutation)).resolves.toBe(true);
    expect(resource.getState()).toMatchObject({
      data: "updated",
      notice: { kind: "success", text: "已同步。" },
    });
  });
});
