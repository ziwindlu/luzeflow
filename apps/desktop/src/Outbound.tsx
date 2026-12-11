import { Badge, ProfileRequired } from "./ui";
import {
  MODE_LABELS,
  type RoutingMode,
  type Snapshot,
  type SubmitWorkbench,
} from "./workbench";

const modes: { mode: RoutingMode; help: string }[] = [
  { mode: "rule", help: "按规则匹配出站" },
  { mode: "global", help: "使用全局策略组" },
  { mode: "direct", help: "直接连接目标" },
];

export function Outbound({
  snapshot,
  available,
  submit,
  onImport,
}: {
  snapshot: Snapshot | null;
  available: boolean;
  submit: SubmitWorkbench;
  onImport: () => void;
}) {
  if (!snapshot?.profile) {
    return (
      <ProfileRequired snapshotReady={snapshot !== null} onImport={onImport} />
    );
  }

  return (
    <div className="page-stack">
      <section className="panel" aria-labelledby="mode-heading">
        <h2 id="mode-heading">路由模式</h2>
        <fieldset
          className="mode-options"
          disabled={!available}
          aria-labelledby="mode-heading"
        >
          {modes.map(({ mode, help }) => (
            <label className="mode-option" key={mode}>
              <input
                type="radio"
                name="routing-mode"
                checked={snapshot.mode === mode}
                onChange={() => void submit({ action: "setMode", mode })}
              />
              <span>
                <strong>{MODE_LABELS[mode]}</strong>
                <small>{help}</small>
              </span>
            </label>
          ))}
        </fieldset>
      </section>

      <section className="panel group-panel" aria-labelledby="groups-heading">
        <div className="panel-heading">
          <h2 id="groups-heading">策略组</h2>
          <span className="muted">
            {snapshot.groups.length} 组 · {snapshot.proxyCount} 个节点
          </span>
        </div>
        {snapshot.groups.length === 0 ? (
          <p className="empty-message">当前配置没有策略组。</p>
        ) : (
          <ul className="group-list">
            {snapshot.groups.map((group) => {
              const selectedOutsideOptions =
                group.selected !== null &&
                !group.options.includes(group.selected);
              return (
                <li className="group-row" key={group.name}>
                  <div className="group-name">
                    <strong>{group.name}</strong>
                    <span className="technical muted">{group.kind}</span>
                  </div>
                  {group.selectable && group.options.length > 0 ? (
                    <select
                      className="field group-select"
                      aria-label={`${group.name} 的节点`}
                      value={group.selected ?? ""}
                      disabled={!available}
                      onChange={(event) =>
                        void submit({
                          action: "selectProxy",
                          group: group.name,
                          node: event.currentTarget.value,
                        })
                      }
                    >
                      <option value="" disabled>
                        选择节点
                      </option>
                      {selectedOutsideOptions && (
                        <option value={group.selected ?? ""} disabled>
                          {group.selected}
                        </option>
                      )}
                      {group.options.map((node) => (
                        <option key={node} value={node}>
                          {node}
                        </option>
                      ))}
                    </select>
                  ) : (
                    <div className="managed-group">
                      <span>{group.selected ?? "暂无节点"}</span>
                      {!group.selectable && <Badge text="内核管理" />}
                    </div>
                  )}
                </li>
              );
            })}
          </ul>
        )}
      </section>
    </div>
  );
}
