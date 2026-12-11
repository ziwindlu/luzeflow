import { type FormEvent, useRef, useState } from "react";
import { Badge, Icon } from "./ui";
import {
  parseSubscriptionUrl,
  redactUrls,
  type Snapshot,
  type SubmitWorkbench,
} from "./workbench";

export function Subscriptions({
  snapshot,
  available,
  busy,
  submit,
}: {
  snapshot: Snapshot | null;
  available: boolean;
  busy: string | null;
  submit: SubmitWorkbench;
}) {
  const profile = snapshot?.profile;
  const fileInput = useRef<HTMLInputElement>(null);
  const [url, setUrl] = useState("");
  const [urlError, setUrlError] = useState(false);

  async function importUrl(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const address = parseSubscriptionUrl(url);
    if (!address) {
      setUrlError(true);
      return;
    }
    if (await submit({ action: "importUrl", url: address })) {
      setUrl("");
    }
  }

  return (
    <div className="page-stack">
      <section
        className="panel subscription-current"
        aria-labelledby="subscription-heading"
      >
        <div>
          <div className="panel-heading">
            <h2 id="subscription-heading">当前订阅</h2>
            {profile && (
              <Badge text={profile.kind === "file" ? "本地文件" : "订阅地址"} />
            )}
          </div>
          <p className="subscription-name">
            {profile
              ? redactUrls(profile.name)
              : snapshot
                ? "尚未导入订阅"
                : "订阅状态待同步"}
          </p>
          <p>
            {profile?.canRefresh
              ? "刷新会重新获取当前地址的配置。"
              : profile
                ? "可重新导入文件以更新配置。"
                : "导入后，这里会显示当前使用的配置。"}
          </p>
        </div>
        {profile?.canRefresh && (
          <button
            className="button"
            type="button"
            disabled={!available}
            onClick={() => void submit({ action: "refresh" })}
          >
            <Icon name="refresh" />
            {busy === "刷新订阅" ? "正在刷新…" : "刷新订阅"}
          </button>
        )}
      </section>

      <div className="panel-grid import-grid">
        <section className="panel import-panel" aria-labelledby="file-heading">
          <div className="panel-heading">
            <span className="panel-icon">
              <Icon name="subscriptions" />
            </span>
            <h2 id="file-heading">本地 YAML 文件</h2>
          </div>
          <p id="file-help">选择 UTF-8 编码的 Clash 配置，最大 8 MiB。</p>
          <input
            ref={fileInput}
            type="file"
            accept=".yaml,.yml,application/yaml,application/x-yaml,text/yaml"
            hidden
            disabled={!available}
            onChange={(event) => {
              const file = event.currentTarget.files?.[0];
              event.currentTarget.value = "";
              if (file) {
                void submit({ action: "importFile", file });
              }
            }}
          />
          <div className="import-actions">
            <button
              className="button button--primary"
              type="button"
              disabled={!available}
              aria-describedby="file-help"
              onClick={() => fileInput.current?.click()}
            >
              {busy === "导入文件" ? "正在导入…" : "选择 YAML 文件"}
            </button>
          </div>
        </section>

        <section className="panel import-panel" aria-labelledby="url-heading">
          <div className="panel-heading">
            <span className="panel-icon">
              <Icon name="link" />
            </span>
            <h2 id="url-heading">订阅地址</h2>
          </div>
          <form onSubmit={(event) => void importUrl(event)}>
            <label className="field-label" htmlFor="subscription-url">
              HTTP 或 HTTPS 链接
            </label>
            <input
              id="subscription-url"
              type="password"
              inputMode="url"
              autoComplete="off"
              autoCapitalize="none"
              spellCheck={false}
              className="field"
              placeholder="https://…"
              value={url}
              disabled={busy !== null}
              aria-invalid={urlError}
              aria-describedby={urlError ? "url-error" : undefined}
              onChange={(event) => {
                setUrl(event.currentTarget.value);
                setUrlError(false);
              }}
            />
            {urlError && (
              <p id="url-error" className="field-error" role="alert">
                请输入完整的 HTTP 或 HTTPS 地址。
              </p>
            )}
            <div className="import-actions">
              <button
                className="button button--primary"
                type="submit"
                disabled={!available || !url.trim()}
              >
                {busy === "导入地址" ? "正在导入…" : "导入地址"}
              </button>
            </div>
          </form>
        </section>
      </div>
    </div>
  );
}
