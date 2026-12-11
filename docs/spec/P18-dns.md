# P18 DNS 配置 — Spec

对应需求见 [P18 DNS 配置](../prd/P18-dns.md)。

## 来源与合并

先按 P4 合并订阅与原有 overlay。现有原生 `dns` 或 `hosts` 覆盖仍有效，并标记为已有本地覆盖。

本机 overlay 的 `dns-override` 保存 `enabled` 与 `config`。启用覆写后，由 `config` 接管表单可编辑的 `dns` 字段以及顶层 `hosts`，其余 DNS 字段继续继承。域名策略列表按输入顺序生成 YAML。恢复原有 DNS 时仅停用覆写，自定义配置可再次启用。私有键仅从 overlay 读取，交给内核前剥离。运行时配置移除 `dns.listen`，继续使用本机代理监听。

## 接口与交互

[`/workbench`](../openapi/luzeflow.yaml) 返回 `dns`，含 `source`、`inherited` 和 `custom`。没有订阅时返回 `null`。列表留空可能表示来源中省略该字段，由内核采用默认值。首次编辑从现有配置起步，缺少常规和引导服务器时填入 `system`。`config.enabled` 控制内核 DNS，覆写启用状态由 `source` 表示。

`saveDns` 接收 `DnsConfig`，保存并启用覆写。`useProfileDns` 恢复继承来源。`useCustomDns` 从 daemon 读取已保存的自定义配置，再次校验并应用。常规服务器在启用内核 DNS 时必填，引导服务器必填。启用 `respectRules` 需要代理节点服务器。域名策略和 Hosts 每行包含唯一域名及一组值。

界面提供 `redir-host` 和 `fake-ip`。旧配置使用 `normal` 时，表单也显示该模式，编辑服务器地址后仍可保留原模式。域名策略与 Hosts 支持通过 YAML 合并键继承的条目。

daemon 先生成并校验候选配置。运行中热加载和出口恢复均成功后，才提交 overlay 和工作台状态。失败使用已有配置回滚路径，页面保留草稿。端点语法、域名策略和地址池最终由官方内核校验。

## 验证

| 层级 | 验收 |
| --- | --- |
| 配置单测 | 来源判断、普通 overlay 兼容、覆写与恢复、域名策略顺序、移除监听字段与格式校验 |
| 工作台测试 | 校验失败保留 overlay，DNS 保存期间网关偏好可独立更新，重启后可一键恢复自定义配置，订阅字节不被改写 |
| 桌面测试 | 初始值、地址列表输入、域名策略与 Hosts、必填校验 |
| 本机内核 | 用本地 DNS 响应和代理 HTTP 请求验证热更新、无效输入及恢复原有 DNS |
