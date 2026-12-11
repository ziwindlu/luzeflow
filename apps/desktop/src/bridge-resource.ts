import { useEffect, useState, useSyncExternalStore } from "react";
import { redactUrls } from "./workbench";

export type Notice = { kind: "success" | "error"; text: string };

type BridgeState<Data> = {
  data: Data | null;
  error: string | null;
  reading: boolean;
  busy: string | null;
  notice: Notice | null;
};

type Mutation<Data> = {
  label: string;
  request: () => Promise<Data>;
  success: string;
  check?: (data: Data) => string | null;
  failure?: string;
};

function errorText(error: unknown) {
  const message = error instanceof Error ? error.message : error;
  return typeof message === "string" && message.trim()
    ? redactUrls(message.trim()).slice(0, 500)
    : "请求失败，请重试。";
}

export function createBridgeResource<Data>(reader: () => Promise<Data>) {
  const listeners = new Set<() => void>();
  let state: BridgeState<Data> = {
    data: null,
    error: null,
    reading: false,
    busy: null,
    notice: null,
  };
  let activeRead: symbol | null = null;

  function publish(patch: Partial<BridgeState<Data>>) {
    state = { ...state, ...patch };
    for (const listener of listeners) {
      listener();
    }
  }

  async function read() {
    if (activeRead || state.busy) {
      return;
    }
    const request = Symbol();
    activeRead = request;
    publish({ reading: true });
    let result: Partial<BridgeState<Data>>;
    try {
      result = { data: await reader(), error: null };
    } catch (error) {
      result = { error: errorText(error) };
    }
    if (activeRead === request) {
      activeRead = null;
      publish({ ...result, reading: false });
    }
  }

  async function mutate(mutation: Mutation<Data>) {
    if (state.busy || state.data === null || state.error !== null) {
      return false;
    }

    activeRead = null;
    publish({ busy: mutation.label, notice: null, reading: false });
    try {
      const data = await mutation.request();
      const problem = mutation.check?.(data);
      const notice: Notice = problem
        ? { kind: "error", text: errorText(problem) }
        : { kind: "success", text: mutation.success };
      publish({ data, busy: null, notice });
      return notice.kind === "success";
    } catch (error) {
      publish({
        busy: null,
        notice: { kind: "error", text: mutation.failure ?? errorText(error) },
      });
      return false;
    }
  }

  return {
    getState: () => state,
    subscribe(listener: () => void) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    read,
    mutate,
    cancelRead() {
      if (activeRead) {
        activeRead = null;
        publish({ reading: false });
      }
    },
    dismissNotice() {
      publish({ notice: null });
    },
  };
}

export function useBridgeResource<Data>(
  reader: () => Promise<Data>,
  enabled = true,
) {
  const [resource] = useState(() => createBridgeResource(reader));
  const state = useSyncExternalStore(
    resource.subscribe,
    resource.getState,
    resource.getState,
  );

  useEffect(() => {
    if (!enabled) {
      return;
    }
    void resource.read();
    const timer = window.setInterval(() => void resource.read(), 1800);
    return () => {
      window.clearInterval(timer);
      resource.cancelRead();
    };
  }, [enabled, resource]);

  return { state, resource };
}
