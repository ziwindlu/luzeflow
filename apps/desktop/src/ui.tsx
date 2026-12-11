import type { Notice } from "./bridge-resource";

const ICON_PATHS = {
  overview:
    "M3.5 3.5h7v7h-7z M13.5 3.5h7v7h-7z M3.5 13.5h7v7h-7z M13.5 13.5h7v7h-7z",
  subscriptions:
    "M7 3.5h7l4 4v13H7a2 2 0 0 1-2-2v-13a2 2 0 0 1 2-2Z M14 3.5v4h4 M9 12h5 M9 16h5",
  rules:
    "m3.5 6 1 1 2-2 M10 6h10 M3.5 12l1 1 2-2 M10 12h10 M3.5 18l1 1 2-2 M10 18h10",
  outbound: "M4 12h15m-4-4 4 4-4 4 M4 6h7 M4 18h7",
  dns: "M9 3h6v5H9z M3 16h6v5H3z M15 16h6v5h-6z M12 8v4m-6 4v-4h12v4",
  logs: "M3.5 4.5h17v15h-17z M7 9l3 3-3 3 M13 15h4",
  gateway: "M3 12h18v8H3z M12 12V4m-3 3 3-3 3 3 M6 16h2m3 0h2m3 0h2",
  tailscale:
    "M5 5h2v2H5z M11 5h2v2h-2z M17 5h2v2h-2z M5 11h2v2H5z M11 11h2v2h-2z M17 11h2v2h-2z M5 17h2v2H5z M11 17h2v2h-2z M17 17h2v2h-2z",
  power: "M12 3v8 M7.2 5.6a8 8 0 1 0 9.6 0",
  link: "M10 14l4-4 M8 16l-1 1a3.5 3.5 0 0 1-5-5l4-4a3.5 3.5 0 0 1 5 0 M16 8l1-1a3.5 3.5 0 0 1 5 5l-4 4a3.5 3.5 0 0 1-5 0",
  copy: "M8 8h12v12H8z M4 16V4h12",
  refresh: "M19 5v5h-5 M19 10a7.5 7.5 0 1 0 .2 4",
  close: "m6 6 12 12 M18 6 6 18",
  arrow: "M4 12h15m-5-5 5 5-5 5",
} as const;

export function Icon({ name }: { name: keyof typeof ICON_PATHS }) {
  return (
    <svg
      aria-hidden="true"
      className="icon"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.65"
      strokeLinecap="round"
      strokeLinejoin="round"
    >
      <path d={ICON_PATHS[name]} />
    </svg>
  );
}

export function Badge({
  text,
  tone = "neutral",
}: {
  text: string;
  tone?: "neutral" | "good" | "warn" | "bad";
}) {
  return <span className={`badge badge--${tone}`}>{text}</span>;
}

export function Feedback({
  notice,
  lastError,
  dismiss,
}: {
  notice: Notice | null;
  lastError?: string | null;
  dismiss: () => void;
}) {
  return (
    <div className="feedback" aria-live="polite" aria-atomic="false">
      {notice && (
        <div className={`notice notice--${notice.kind}`}>
          <span>{notice.text}</span>
          <button
            className="icon-button"
            type="button"
            aria-label="关闭通知"
            onClick={dismiss}
          >
            <Icon name="close" />
          </button>
        </div>
      )}
      {lastError && lastError !== notice?.text && (
        <div className="notice notice--error">{lastError}</div>
      )}
    </div>
  );
}

export function ProfileRequired({
  snapshotReady,
  onImport,
}: {
  snapshotReady: boolean;
  onImport: () => void;
}) {
  return (
    <section className="panel empty-panel" aria-label="订阅状态">
      <h2>{snapshotReady ? "尚未导入订阅" : "订阅状态待同步"}</h2>
      {snapshotReady && (
        <>
          <p>导入 Clash YAML 后即可配置规则和出站。</p>
          <button
            className="button button--primary"
            type="button"
            onClick={onImport}
          >
            导入订阅
          </button>
        </>
      )}
    </section>
  );
}
