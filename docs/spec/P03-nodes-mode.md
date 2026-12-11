# P3 节点与模式 — Spec

对应 PRD：[prd/P03-nodes-mode.md](../prd/P03-nodes-mode.md)

## Overlay

- `mode`: `rule` \| `global` \| `direct`
- `selected-proxy`: 节点名；空表示未选
- 节点列表：运行时 YAML 的 `proxies`（订阅 ∪ overlay 整段替换后的结果）

选中与模式只写 overlay。`selected-proxy` 在交给 sidecar 前剥离（见 P4），daemon 负责把选中映射到内核需要的 runtime 字段（例如相应 `proxy-groups` 的 now / 通过内核 API）。GUI 禁止直连 `9090`。

## API

经 `GET|PUT /config` 的 overlay 整文档替换。GUI/CLI 先 GET 再 PUT。

桌面会话通过 `/workbench` 的 `setMode` 更新 `mode`，通过 `selectProxy` 在 `selected-proxies` 中保存每个手动代理组的出口。内核运行时由 `luzeflowd` 调用内核 API 获取实际代理组及可选节点，并在重启或重载后恢复仍可用的选择。全局模式使用 `GLOBAL` 组，规则模式按规则命中的策略组路由。

## 验证

| 阶段 | 步骤 | 期望 |
| --- | --- | --- |
| 现在 | 无独立单测也可；P4 merge 覆盖顶层键 | overlay `mode` 覆盖订阅 |
| 功能 | 选节点后读订阅文件 | 无变化 |
| 功能 | merge 后的 runtime | sidecar 使用新 mode/选中 |
