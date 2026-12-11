import { useEffect, useMemo, useRef, useState } from "react";
import {
  createRuleDraft,
  DOMAIN_RULE_TYPES,
  type DomainRuleType,
  domainRuleLine,
  prepareRuleDraft,
  type RuleDraft,
  type RuleOrderAction,
  readDomainRule,
  ruleTargets,
  type SetRuleDraft,
  saveRuleDraft,
  subscriptionRulePage,
  updateRuleOrder,
} from "./routing-rules";
import { Badge, Icon, ProfileRequired } from "./ui";
import { MODE_LABELS, type Snapshot, type SubmitWorkbench } from "./workbench";

function RuleEditor({
  draft,
  setDraft,
  userRules,
  targets,
  available,
  busy,
  submit,
}: {
  draft: RuleDraft;
  setDraft: SetRuleDraft;
  userRules: string[];
  targets: string[];
  available: boolean;
  busy: string | null;
  submit: SubmitWorkbench;
}) {
  const { index, input } = draft;
  const conditionField = useRef<HTMLInputElement>(null);
  const clashField = useRef<HTMLTextAreaElement>(null);
  const result = prepareRuleDraft(draft, userRules, targets);
  const raw = input.kind === "clash";
  const targetMissing = !raw && !targets.includes(input.target);
  const hasText = raw ? input.text.trim() : input.value.trim();
  const problem =
    hasText || result.conflict || targetMissing ? result.error : null;

  useEffect(() => {
    (raw ? clashField.current : conditionField.current)?.focus();
  }, [raw]);

  return (
    <form
      className="rules-editor"
      aria-labelledby="rule-form-heading"
      onSubmit={(event) => {
        event.preventDefault();
        if (available && result.request) {
          void saveRuleDraft(draft, result.request, submit, setDraft);
        }
      }}
    >
      <div className="rules-panel-heading">
        <h3 id="rule-form-heading">
          {index === null
            ? raw
              ? "粘贴 Clash 规则"
              : "新增规则"
            : `编辑第 ${index + 1} 条规则`}
        </h3>
        {!raw && (
          <button
            className="button button--quiet"
            type="button"
            disabled={busy !== null}
            onClick={() =>
              setDraft({
                ...draft,
                input: {
                  kind: "clash",
                  text: input.value.trim() ? domainRuleLine(input) : "",
                },
              })
            }
          >
            改用 Clash 输入
          </button>
        )}
      </div>
      {raw ? (
        <>
          <label className="field-label" htmlFor="rule-clash-input">
            Clash 原始规则
          </label>
          <p className="muted" id="rule-clash-help">
            {index === null
              ? "每行一条，按粘贴顺序置顶。"
              : "修改这一条规则，保存后保留原位置。"}
          </p>
          <textarea
            ref={clashField}
            id="rule-clash-input"
            className="field rule-editor"
            rows={5}
            spellCheck={false}
            autoCapitalize="none"
            autoComplete="off"
            disabled={busy !== null}
            value={input.text}
            placeholder={
              index === null
                ? "DOMAIN-SUFFIX,example.com,DIRECT\nIP-CIDR6,2001:db8::/32,REJECT,no-resolve"
                : undefined
            }
            aria-describedby="rule-clash-help rule-draft-status"
            aria-invalid={Boolean(problem && !result.conflict)}
            onChange={(event) =>
              setDraft({
                ...draft,
                input: { ...input, text: event.currentTarget.value },
              })
            }
          />
        </>
      ) : (
        <div className="rules-form-fields">
          <label className="field-label">
            匹配类型
            <select
              className="field"
              value={input.type}
              disabled={busy !== null}
              onChange={(event) =>
                setDraft({
                  ...draft,
                  input: {
                    ...input,
                    type: event.currentTarget.value as DomainRuleType,
                  },
                })
              }
            >
              {DOMAIN_RULE_TYPES.map(({ value, label }) => (
                <option key={value} value={value}>
                  {label}
                </option>
              ))}
            </select>
          </label>
          <label className="field-label">
            匹配条件
            <input
              ref={conditionField}
              className="field"
              type="text"
              value={input.value}
              placeholder={
                DOMAIN_RULE_TYPES.find(({ value }) => value === input.type)
                  ?.placeholder
              }
              spellCheck={false}
              autoCapitalize="none"
              autoComplete="off"
              aria-describedby="rule-draft-status"
              aria-invalid={Boolean(
                problem && !result.conflict && !targetMissing,
              )}
              disabled={busy !== null}
              onChange={(event) =>
                setDraft({
                  ...draft,
                  input: { ...input, value: event.currentTarget.value },
                })
              }
            />
          </label>
          <label className="field-label">
            出站
            <select
              className="field"
              value={input.target}
              disabled={busy !== null}
              aria-describedby="rule-draft-status"
              aria-invalid={targetMissing}
              onChange={(event) =>
                setDraft({
                  ...draft,
                  input: { ...input, target: event.currentTarget.value },
                })
              }
            >
              <option value="DIRECT">直连</option>
              <option value="REJECT">拒绝</option>
              {targets.length > 2 && (
                <optgroup label="代理组">
                  {targets.slice(2).map((target) => (
                    <option key={target} value={target}>
                      {target}
                    </option>
                  ))}
                </optgroup>
              )}
              {targetMissing && (
                <option value={input.target} disabled>
                  {input.target}（当前不可用）
                </option>
              )}
            </select>
          </label>
        </div>
      )}

      <div className="rules-editor-footer">
        <span id="rule-draft-status" className="field-error" role="status">
          {problem}
        </span>
        <div className="button-row">
          <button
            className="button button--quiet"
            type="button"
            disabled={busy !== null}
            onClick={() => setDraft(null)}
          >
            取消
          </button>
          <button
            className="button button--primary"
            type="submit"
            disabled={!available || result.request === null}
          >
            {busy === "保存自定义规则" ? "正在保存…" : "保存规则"}
          </button>
        </div>
      </div>
    </form>
  );
}

function CustomRuleRow({
  rule,
  index,
  last,
  editable,
  onEdit,
  onAction,
}: {
  rule: string;
  index: number;
  last: boolean;
  editable: boolean;
  onEdit: () => void;
  onAction: (action: RuleOrderAction) => void;
}) {
  const domain = readDomainRule(rule);
  const match = DOMAIN_RULE_TYPES.find(({ value }) => value === domain?.type);
  const target = domain?.target;
  const number = index + 1;

  return (
    <li>
      <div className="rules-custom-row">
        <div className="rules-custom-value">
          {domain && match ? (
            <>
              <span className="muted">{match.label}</span>
              <code>{domain.value}</code>
              <Badge
                text={
                  target === "DIRECT"
                    ? "直连"
                    : target === "REJECT"
                      ? "拒绝"
                      : domain.target
                }
              />
            </>
          ) : (
            <code>{rule}</code>
          )}
        </div>
        <div className="rules-row-actions">
          <button
            className="button button--quiet"
            type="button"
            aria-label={`编辑第 ${number} 条规则`}
            disabled={!editable}
            onClick={onEdit}
          >
            编辑
          </button>
          <button
            className="button button--quiet"
            type="button"
            aria-label={`上移第 ${number} 条规则`}
            disabled={!editable || index === 0}
            onClick={() => onAction("up")}
          >
            上移
          </button>
          <button
            className="button button--quiet"
            type="button"
            aria-label={`下移第 ${number} 条规则`}
            disabled={!editable || last}
            onClick={() => onAction("down")}
          >
            下移
          </button>
          <button
            className="button button--quiet"
            type="button"
            aria-label={`删除第 ${number} 条规则`}
            disabled={!editable}
            onClick={() => onAction("remove")}
          >
            删除
          </button>
        </div>
      </div>
    </li>
  );
}

function SubscriptionRules({
  rules,
  overridden,
  canCustomize,
  onCustomize,
}: {
  rules: string[];
  overridden: boolean;
  canCustomize: boolean;
  onCustomize: (rule: string) => void;
}) {
  const [query, setQuery] = useState("");
  const [requestedPage, setPage] = useState(0);
  const { lines, total, page, pageCount } = useMemo(
    () => subscriptionRulePage(rules, query, requestedPage),
    [rules, query, requestedPage],
  );

  return (
    <section className="panel" aria-labelledby="subscription-rules-heading">
      <div className="rules-panel-heading">
        <div className="panel-heading">
          <h2 id="subscription-rules-heading">订阅规则</h2>
          <span className="muted">{rules.length} 条 · 只读</span>
        </div>
        {rules.length > 0 && (
          <input
            className="field rules-search"
            type="search"
            aria-label="搜索订阅规则"
            placeholder="搜索订阅规则"
            value={query}
            onChange={(event) => {
              setQuery(event.currentTarget.value);
              setPage(0);
            }}
          />
        )}
      </div>
      {overridden && <p>旧版整组覆盖存在，订阅规则暂不参与匹配。</p>}
      {rules.length === 0 && <p className="empty-message">订阅未包含规则。</p>}
      {rules.length > 0 && lines.length === 0 && (
        <p className="empty-message" role="status">
          没有找到匹配的订阅规则。
        </p>
      )}
      {lines.length > 0 && (
        <div key={`${page}:${query}`} className="rules-source-scroll">
          <ol className="rules-source-list" aria-label="订阅规则原文">
            {lines.map(({ rule, number }) => (
              <li key={number} value={number}>
                <div className="rules-custom-row">
                  <code>{rule}</code>
                  <button
                    className="button button--quiet rules-copy-row"
                    type="button"
                    disabled={!canCustomize}
                    aria-label={`将第 ${number} 条订阅规则设为自定义`}
                    onClick={() => onCustomize(rule)}
                  >
                    设为自定义
                  </button>
                </div>
              </li>
            ))}
          </ol>
        </div>
      )}
      {lines.length > 0 && (pageCount > 1 || query.trim()) && (
        <div className="rules-pagination">
          <span className="muted" role="status">
            {total} 条 · 第 {page + 1} / {pageCount} 页
          </span>
          {pageCount > 1 && (
            <div className="button-row">
              <button
                className="button"
                type="button"
                disabled={page === 0}
                onClick={() => setPage(page - 1)}
              >
                上一页
              </button>
              <button
                className="button"
                type="button"
                disabled={page + 1 === pageCount}
                onClick={() => setPage(page + 1)}
              >
                下一页
              </button>
            </div>
          )}
        </div>
      )}
    </section>
  );
}

function LegacyRules({
  rules,
  available,
  submit,
}: {
  rules: string[];
  available: boolean;
  submit: SubmitWorkbench;
}) {
  const [confirming, setConfirming] = useState(false);
  const [copied, setCopied] = useState<{
    text: string;
    success: boolean;
  } | null>(null);
  const source = useRef<HTMLTextAreaElement>(null);
  const text = rules.join("\n");

  async function copy() {
    try {
      await navigator.clipboard.writeText(text);
      setCopied({ text, success: true });
    } catch {
      source.current?.focus();
      source.current?.select();
      let success = false;
      try {
        success = document.execCommand("copy");
      } catch {
        success = false;
      }
      setCopied({ text, success });
    }
  }

  return (
    <section className="panel" aria-labelledby="legacy-rules-heading">
      <div className="rules-panel-heading">
        <div className="panel-heading">
          <h2 id="legacy-rules-heading">旧版整组覆盖</h2>
          <span className="muted">{rules.length} 条</span>
        </div>
        {text && (
          <button
            className="button button--quiet"
            type="button"
            onClick={() => void copy()}
          >
            <Icon name="copy" />
            复制旧版规则
          </button>
        )}
      </div>
      <p>规则模式下，旧版覆盖接在自定义规则之后，取代原始订阅规则。</p>
      {text ? (
        <textarea
          ref={source}
          className="field rule-editor"
          aria-label="旧版整组覆盖原文"
          readOnly
          rows={5}
          value={text}
        />
      ) : (
        <p className="empty-message">旧版覆盖列表为空。</p>
      )}
      {copied?.text === text && (
        <p className="muted" role="status">
          {copied.success
            ? "已复制旧版规则。"
            : "已选中旧版规则，请按 ⌘C 复制。"}
        </p>
      )}
      {confirming ? (
        <div className="rules-restore">
          <p id="rules-restore-help">
            恢复后将清除旧版整组覆盖，订阅规则接在自定义规则之后。
          </p>
          <div className="button-row">
            <button
              className="button button--quiet"
              type="button"
              onClick={() => setConfirming(false)}
            >
              取消
            </button>
            <button
              className="button button--primary"
              type="button"
              aria-describedby="rules-restore-help"
              disabled={!available}
              onClick={() => void submit({ action: "resetRules" })}
            >
              确认恢复
            </button>
          </div>
        </div>
      ) : (
        <div className="rules-restore">
          <button
            className="button"
            type="button"
            disabled={!available}
            onClick={() => setConfirming(true)}
          >
            恢复订阅规则
          </button>
        </div>
      )}
    </section>
  );
}

export function Rules({
  snapshot,
  draft,
  setDraft,
  available,
  busy,
  submit,
  onImport,
}: {
  snapshot: Snapshot | null;
  draft: RuleDraft | null;
  setDraft: SetRuleDraft;
  available: boolean;
  busy: string | null;
  submit: SubmitWorkbench;
  onImport: () => void;
}) {
  if (!snapshot?.profile) {
    return (
      <ProfileRequired snapshotReady={snapshot !== null} onImport={onImport} />
    );
  }

  const { userRules, subscriptionRules, rulesOverridden, mode, running } =
    snapshot;
  const targets = ruleTargets(snapshot.groups);
  const editable = available && !draft;
  const occurrences = new Map<string, number>();

  function changeRow(index: number, action: RuleOrderAction) {
    const operation = updateRuleOrder(userRules, index, action);
    if (editable && operation) {
      void submit(operation);
    }
  }

  return (
    <div className="page-stack">
      <section className="panel" aria-labelledby="custom-rules-heading">
        <div className="rules-panel-heading">
          <div className="panel-heading">
            <h2 id="custom-rules-heading">自定义规则</h2>
            <span className="muted">{userRules.length} 条</span>
          </div>
          {!draft && (
            <div className="button-row">
              <button
                className="button"
                type="button"
                disabled={!editable}
                onClick={() =>
                  setDraft(createRuleDraft(userRules, targets, { raw: true }))
                }
              >
                粘贴 Clash 规则
              </button>
              <button
                className="button button--primary"
                type="button"
                disabled={!editable}
                onClick={() => setDraft(createRuleDraft(userRules, targets))}
              >
                新增规则
              </button>
            </div>
          )}
        </div>
        <p>
          从上到下优先匹配，再匹配{rulesOverridden ? "旧版覆盖" : "订阅规则"}。
        </p>
        {mode !== "rule" ? (
          <p className="rules-mode-note">
            当前为{MODE_LABELS[mode]}模式。{!running && "代理已停止。"}
            规则仅在规则模式下匹配。
          </p>
        ) : (
          !running && (
            <p className="rules-mode-note">
              代理已停止。启动代理后按规则顺序匹配。
            </p>
          )
        )}
        {draft && (
          <RuleEditor
            draft={draft}
            setDraft={setDraft}
            userRules={userRules}
            targets={targets}
            available={available}
            busy={busy}
            submit={submit}
          />
        )}
        {userRules.length === 0 ? (
          <p className="empty-message">暂无自定义规则。</p>
        ) : (
          <ol className="rules-custom-list">
            {userRules.map((rule, index) => {
              const occurrence = (occurrences.get(rule) ?? 0) + 1;
              occurrences.set(rule, occurrence);
              return (
                <CustomRuleRow
                  key={`${occurrence}:${rule}`}
                  rule={rule}
                  index={index}
                  last={index + 1 === userRules.length}
                  editable={editable}
                  onEdit={() =>
                    setDraft(createRuleDraft(userRules, targets, { index }))
                  }
                  onAction={(action) => changeRow(index, action)}
                />
              );
            })}
          </ol>
        )}
      </section>
      {rulesOverridden && (
        <LegacyRules
          rules={snapshot.rules.slice(userRules.length)}
          available={available}
          submit={submit}
        />
      )}
      <SubscriptionRules
        rules={subscriptionRules}
        overridden={rulesOverridden}
        canCustomize={editable}
        onCustomize={(sourceRule) =>
          setDraft(createRuleDraft(userRules, targets, { sourceRule }))
        }
      />
    </div>
  );
}
