import { type FormEvent, useId, useState } from "react";
import { KERNEL_ENGINE } from "./copy";
import {
  createDnsDraft,
  type DnsConfig,
  type DnsDraft,
  type DnsMappingDraft,
  type DnsView,
  parseDnsDraft,
  saveDnsDraft,
} from "./dns-settings";
import { Badge } from "./ui";
import type { SubmitWorkbench } from "./workbench";

const SOURCE_LABELS = {
  subscription: "订阅配置",
  overlay: "已有本地覆盖",
  custom: "自定义配置",
} satisfies Record<DnsView["source"], string>;

const MODE_LABELS = {
  "redir-host": "返回真实 IP（redir-host）",
  "fake-ip": "返回 Fake IP（fake-ip）",
  normal: "普通解析（normal）",
} satisfies Record<DnsConfig["mode"], string>;

const FILTER_LABELS = {
  blacklist: "黑名单",
  whitelist: "白名单",
  rule: "规则",
} satisfies Record<DnsConfig["fakeIpFilterMode"], string>;

const MAIN_SERVERS = [
  ["nameservers", "主 DNS", "填写服务器 IP、DoH 地址或 system。"],
  [
    "bootstrapNameservers",
    "引导 DNS",
    "填写 IP 或 system，用于解析上游 DNS 的域名。",
  ],
] as const;

const ADVANCED_SERVERS = [
  ["proxyNameservers", "代理节点 DNS"],
  ["directNameservers", "直连 DNS"],
  ["fallbackNameservers", "备用 DNS"],
] as const;

const ADVANCED_SWITCHES = [
  ["respectRules", "DNS 查询遵循路由规则"],
  ["directFollowPolicy", "直连 DNS 遵循域名策略"],
  ["useHosts", "使用 Hosts 配置"],
  ["useSystemHosts", "使用系统 Hosts"],
] as const;

const FAKE_IP_RANGES = [
  ["fakeIpRange", "Fake IP IPv4 地址池", "198.18.0.1/16"],
  ["fakeIpRange6", "Fake IP IPv6 地址池", "fd00::1/64"],
] as const;

const MAPPINGS = [
  {
    field: "policies",
    label: "域名策略",
    valueLabel: "DNS 服务器（每行一项）",
    example: "https://dns.example/dns-query",
  },
  {
    field: "hosts",
    label: "Hosts",
    valueLabel: "IP 或域名（每行一项）",
    example: "192.0.2.10",
  },
] as const;

function onOff(value: boolean) {
  return value ? "开启" : "关闭";
}

function DnsValue({
  label,
  value,
  code = false,
}: {
  label: string;
  value: string;
  code?: boolean;
}) {
  return (
    <div>
      <dt className="field-label">{label}</dt>
      <dd className={code && value ? "dns-code" : undefined}>
        {value || "未配置"}
      </dd>
    </div>
  );
}

function DnsReadout({ config }: { config: DnsConfig }) {
  return (
    <>
      <dl className="dns-grid dns-readout">
        <DnsValue label="解析器" value={onOff(config.enabled)} />
        <DnsValue label="解析模式" value={MODE_LABELS[config.mode]} />
        <DnsValue label="IPv6 解析" value={onOff(config.ipv6)} />
        {MAIN_SERVERS.map(([field, label]) => (
          <DnsValue
            key={field}
            label={label}
            value={config[field].join("\n")}
            code
          />
        ))}
      </dl>
      <details className="dns-disclosure">
        <summary>查看高级设置</summary>
        <dl className="dns-grid dns-readout">
          {ADVANCED_SERVERS.map(([field, label]) => (
            <DnsValue
              key={field}
              label={label}
              value={config[field].join("\n")}
              code
            />
          ))}
          {ADVANCED_SWITCHES.map(([field, label]) => (
            <DnsValue key={field} label={label} value={onOff(config[field])} />
          ))}
          {FAKE_IP_RANGES.map(([field, label]) => (
            <DnsValue key={field} label={label} value={config[field]} code />
          ))}
          <DnsValue
            label="Fake IP 过滤模式"
            value={FILTER_LABELS[config.fakeIpFilterMode]}
          />
          <DnsValue
            label="Fake IP 过滤列表"
            value={config.fakeIpFilter.join("\n")}
            code
          />
          {MAPPINGS.map(({ field, label }) => (
            <DnsValue
              key={field}
              label={label}
              value={config[field]
                .map(({ domain, values }) => `${domain} → ${values.join("、")}`)
                .join("\n")}
              code
            />
          ))}
        </dl>
      </details>
    </>
  );
}

function DnsListField({
  label,
  value,
  placeholder,
  hint,
  onChange,
}: {
  label: string;
  value: string;
  placeholder: string;
  hint?: string;
  onChange: (value: string) => void;
}) {
  const id = useId();
  const hintId = hint ? `${id}-hint` : undefined;
  return (
    <div className="dns-field">
      <label className="field-label" htmlFor={id}>
        {label}
      </label>
      <textarea
        id={id}
        aria-describedby={hintId}
        className="field dns-code dns-list"
        rows={2}
        spellCheck={false}
        autoCapitalize="none"
        autoComplete="off"
        value={value}
        placeholder={placeholder}
        onChange={(event) => onChange(event.currentTarget.value)}
      />
      {hint && (
        <small className="muted" id={hintId}>
          {hint}
        </small>
      )}
    </div>
  );
}

function DnsSwitch({
  label,
  checked,
  onChange,
}: {
  label: string;
  checked: boolean;
  onChange: (value: boolean) => void;
}) {
  return (
    <label className="dns-switch">
      <input
        type="checkbox"
        checked={checked}
        onChange={(event) => onChange(event.currentTarget.checked)}
      />
      {label}
    </label>
  );
}

function MappingEditor({
  mapping,
  rows,
  onChange,
}: {
  mapping: (typeof MAPPINGS)[number];
  rows: DnsMappingDraft[];
  onChange: (rows: DnsMappingDraft[]) => void;
}) {
  function edit(id: number, patch: Partial<Omit<DnsMappingDraft, "id">>) {
    onChange(rows.map((row) => (row.id === id ? { ...row, ...patch } : row)));
  }

  function addRow() {
    const id = (rows[rows.length - 1]?.id ?? -1) + 1;
    onChange([...rows, { id, domain: "", values: "" }]);
  }

  return (
    <section className="dns-mappings">
      <div className="dns-heading">
        <h3>{mapping.label}</h3>
        <button className="button" type="button" onClick={addRow}>
          添加{mapping.label === "Hosts" ? " Hosts 条目" : "域名策略"}
        </button>
      </div>
      {rows.map((row, index) => (
        <fieldset key={row.id} className="dns-entry">
          <legend className="sr-only">
            {mapping.label}第 {index + 1} 条
          </legend>
          <label className="field-label dns-field">
            域名
            <input
              className="field dns-code"
              value={row.domain}
              placeholder="+.example.com"
              spellCheck={false}
              autoCapitalize="none"
              autoComplete="off"
              onChange={(event) =>
                edit(row.id, { domain: event.currentTarget.value })
              }
            />
          </label>
          <DnsListField
            label={mapping.valueLabel}
            value={row.values}
            placeholder={mapping.example}
            onChange={(values) => edit(row.id, { values })}
          />
          <button
            className="button button--quiet"
            type="button"
            aria-label={`移除${mapping.label}第 ${index + 1} 条`}
            onClick={() =>
              onChange(rows.filter((entry) => entry.id !== row.id))
            }
          >
            移除
          </button>
        </fieldset>
      ))}
    </section>
  );
}

function DnsFields({
  draft,
  update,
  disabled,
  supportsNormal,
}: {
  draft: DnsDraft;
  update: (patch: Partial<DnsDraft>) => void;
  disabled: boolean;
  supportsNormal: boolean;
}) {
  return (
    <fieldset className="dns-form-fields" disabled={disabled}>
      <legend className="sr-only">内核 DNS 选项</legend>
      <div className="dns-switch-row">
        <DnsSwitch
          label="启用内核 DNS 解析器"
          checked={draft.enabled}
          onChange={(enabled) => update({ enabled })}
        />
        <DnsSwitch
          label="解析 IPv6"
          checked={draft.ipv6}
          onChange={(ipv6) => update({ ipv6 })}
        />
      </div>
      <div className="dns-grid">
        <label className="field-label dns-field">
          解析模式
          <select
            className="field"
            value={draft.mode}
            onChange={(event) =>
              update({ mode: event.currentTarget.value as DnsConfig["mode"] })
            }
          >
            {Object.entries(MODE_LABELS)
              .filter(([value]) => value !== "normal" || supportsNormal)
              .map(([value, label]) => (
                <option key={value} value={value}>
                  {label}
                </option>
              ))}
          </select>
        </label>
        {MAIN_SERVERS.map(([field, label, hint]) => (
          <DnsListField
            key={field}
            label={label}
            value={draft[field]}
            placeholder="system"
            hint={hint}
            onChange={(value) => update({ [field]: value })}
          />
        ))}
      </div>
      <details className="dns-disclosure">
        <summary>高级设置</summary>
        <div className="dns-grid">
          {ADVANCED_SERVERS.map(([field, label]) => (
            <DnsListField
              key={field}
              label={label}
              value={draft[field]}
              placeholder="https://dns.example/dns-query"
              onChange={(value) => update({ [field]: value })}
            />
          ))}
        </div>
        <div className="dns-switch-row">
          {ADVANCED_SWITCHES.map(([field, label]) => (
            <DnsSwitch
              key={field}
              label={label}
              checked={draft[field]}
              onChange={(value) => update({ [field]: value })}
            />
          ))}
        </div>
        <div className="dns-grid">
          {FAKE_IP_RANGES.map(([field, label, placeholder]) => (
            <label className="field-label dns-field" key={field}>
              {label}
              <input
                className="field dns-code"
                value={draft[field]}
                placeholder={placeholder}
                spellCheck={false}
                autoCapitalize="none"
                autoComplete="off"
                onChange={(event) =>
                  update({ [field]: event.currentTarget.value })
                }
              />
            </label>
          ))}
          <label className="field-label dns-field">
            Fake IP 过滤模式
            <select
              className="field"
              value={draft.fakeIpFilterMode}
              onChange={(event) =>
                update({
                  fakeIpFilterMode: event.currentTarget
                    .value as DnsConfig["fakeIpFilterMode"],
                })
              }
            >
              {Object.entries(FILTER_LABELS).map(([value, label]) => (
                <option key={value} value={value}>
                  {label}
                </option>
              ))}
            </select>
          </label>
          <DnsListField
            label="Fake IP 过滤列表"
            value={draft.fakeIpFilter}
            placeholder="+.example.com"
            onChange={(fakeIpFilter) => update({ fakeIpFilter })}
          />
        </div>
        {MAPPINGS.map((mapping) => (
          <MappingEditor
            key={mapping.field}
            mapping={mapping}
            rows={draft[mapping.field]}
            onChange={(rows) => update({ [mapping.field]: rows })}
          />
        ))}
      </details>
    </fieldset>
  );
}

export function Dns({
  view,
  snapshotReady,
  available,
  busy,
  submit,
  onImport,
}: {
  view: DnsView | null;
  snapshotReady: boolean;
  available: boolean;
  busy: string | null;
  submit: SubmitWorkbench;
  onImport: () => void;
}) {
  const [draft, setDraft] = useState<DnsDraft | null>(null);

  if (!view) {
    return (
      <section className="panel empty-panel" aria-label="DNS 设置">
        <h2>{snapshotReady ? "尚未导入订阅" : "正在读取 DNS 设置"}</h2>
        {snapshotReady && (
          <>
            <p>导入 Clash YAML 后即可查看继承的 DNS 并自定义解析设置。</p>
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

  const customActive = view.source === "custom";
  const active = (customActive && view.custom) || view.inherited;
  const canSubmit = available && busy === null;
  const validation = draft ? parseDnsDraft(draft).error : null;

  async function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (draft && canSubmit) {
      const next = await saveDnsDraft(draft, submit);
      setDraft((current) => (current === draft ? next : current));
    }
  }

  return (
    <div className="page-stack">
      <section className="panel" aria-labelledby="dns-config-heading">
        <div className="dns-heading">
          <div>
            <div className="panel-heading">
              <h2 id="dns-config-heading">当前 DNS 配置</h2>
              <Badge
                text={SOURCE_LABELS[view.source]}
                tone={customActive ? "good" : "neutral"}
              />
            </div>
            <p>用于 {KERNEL_ENGINE}的内部域名解析。</p>
          </div>
          {!draft && (
            <div className="button-row">
              {view.custom && (
                <button
                  className="button"
                  type="button"
                  disabled={!canSubmit}
                  onClick={() =>
                    void submit({
                      action: customActive ? "useProfileDns" : "useCustomDns",
                    })
                  }
                >
                  {customActive ? "恢复原有 DNS" : "使用已保存的 DNS"}
                </button>
              )}
              <button
                className="button button--primary"
                type="button"
                disabled={busy !== null}
                onClick={() => setDraft(createDnsDraft(view))}
              >
                {view.custom ? "编辑自定义 DNS" : "新建自定义 DNS"}
              </button>
            </div>
          )}
        </div>
        {!draft && <DnsReadout config={active} />}
        {(customActive || draft) && (
          <details className="dns-disclosure">
            <summary>查看继承配置</summary>
            <DnsReadout config={view.inherited} />
          </details>
        )}
      </section>
      {draft && (
        <form
          className="panel"
          aria-labelledby="dns-editor-heading"
          onSubmit={(event) => void save(event)}
        >
          <div className="panel-heading">
            <h2 id="dns-editor-heading">自定义 DNS</h2>
            <Badge text="本地草稿" tone="warn" />
          </div>
          <p>列表每行一项，可保留地址的查询参数与 # 标签。</p>
          <DnsFields
            draft={draft}
            supportsNormal={
              view.inherited.mode === "normal" ||
              view.custom?.mode === "normal" ||
              draft.mode === "normal"
            }
            update={(patch) =>
              setDraft((current) => (current ? { ...current, ...patch } : null))
            }
            disabled={busy !== null}
          />
          <div className="editor-actions">
            <div className="field-error" aria-live="polite">
              {validation}
            </div>
            <div className="button-row">
              <button
                className="button button--quiet"
                type="button"
                disabled={busy !== null}
                onClick={() => setDraft(null)}
              >
                放弃草稿
              </button>
              <button
                className="button button--primary"
                type="submit"
                disabled={!canSubmit || validation !== null}
              >
                保存并应用
              </button>
            </div>
          </div>
        </form>
      )}
    </div>
  );
}
