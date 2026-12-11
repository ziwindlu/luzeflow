import { useMemo, useState } from "react";
import { Badge } from "./ui";
import { filterLogs, type LogEntry, logLevel, redactUrls } from "./workbench";

const logTime = new Intl.DateTimeFormat("zh-CN", {
  month: "2-digit",
  day: "2-digit",
  hour: "2-digit",
  minute: "2-digit",
  second: "2-digit",
  hourCycle: "h23",
});

function LogTime({ milliseconds }: { milliseconds: number }) {
  const date = new Date(milliseconds);
  if (Number.isNaN(date.valueOf())) {
    return <>—</>;
  }
  return <time dateTime={date.toISOString()}>{logTime.format(date)}</time>;
}

function levelTone(level: string) {
  if (level === "error" || level === "fatal") {
    return "bad";
  }
  if (level === "warn") {
    return "warn";
  }
  return level === "info" ? "good" : "neutral";
}

export function Logs({ logs }: { logs: LogEntry[] | null }) {
  const [query, setQuery] = useState("");
  const [level, setLevel] = useState("");
  const levels = useMemo(() => {
    const options = new Set((logs ?? []).map((entry) => logLevel(entry.level)));
    if (level) {
      options.add(level);
    }
    return [...options].sort();
  }, [level, logs]);
  const visible = useMemo(
    () => filterLogs(logs ?? [], query, level),
    [level, logs, query],
  );

  return (
    <section className="panel logs-panel" aria-labelledby="logs-heading">
      <div className="panel-heading">
        <h2 id="logs-heading">运行日志</h2>
        {logs && (
          <span className="muted">
            显示 {visible.length} / {logs.length} 条
          </span>
        )}
      </div>
      <div className="log-filters">
        <div>
          <label className="field-label" htmlFor="log-search">
            搜索日志
          </label>
          <input
            className="field"
            id="log-search"
            type="search"
            placeholder="搜索消息或级别"
            value={query}
            onChange={(event) => setQuery(event.currentTarget.value)}
          />
        </div>
        <div>
          <label className="field-label" htmlFor="log-level">
            日志级别
          </label>
          <select
            className="field"
            id="log-level"
            value={level}
            onChange={(event) => setLevel(event.currentTarget.value)}
          >
            <option value="">全部级别</option>
            {levels.map((value) => (
              <option value={value} key={value}>
                {redactUrls(value).toUpperCase()}
              </option>
            ))}
          </select>
        </div>
      </div>
      {visible.length === 0 ? (
        <p className="empty-message">
          {!logs
            ? "连接后显示日志。"
            : logs.length === 0
              ? "暂无日志。"
              : "没有符合筛选条件的日志。"}
        </p>
      ) : (
        <table className="log-table">
          <thead>
            <tr>
              <th scope="col">本地时间</th>
              <th scope="col">级别</th>
              <th scope="col">消息</th>
            </tr>
          </thead>
          <tbody>
            {visible.map((entry) => (
              <tr key={entry.id}>
                <td className="log-time">
                  <LogTime milliseconds={entry.time} />
                </td>
                <td>
                  <Badge
                    text={redactUrls(entry.level).toUpperCase()}
                    tone={levelTone(entry.level)}
                  />
                </td>
                <td className="log-message">{entry.message}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </section>
  );
}
