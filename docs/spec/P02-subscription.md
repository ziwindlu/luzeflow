# P2 导入订阅 — Spec

对应 PRD：[prd/P02-subscription.md](../prd/P02-subscription.md)

## 数据

- 必须是 YAML mapping。非 mapping → 导入失败，不覆盖已有 `subscriptions/current.yaml`。
- Luzeflow **不得**为了补端口、插入 rewrite、插入 CA 而改这份文件。
- 刷新 = 用新内容整体替换 `current.yaml`，然后重新 merge。
- 桌面支持本地 UTF-8 YAML 与 HTTP(S) 链接订阅，最大 8 MiB。存盘使用原始字节。
- 链接订阅保留来源，供用户手动刷新。公开给桌面的快照只报告来源类型与显示名。
- 在启用会话中，内核须通过校验并成功加载新的运行时配置，才提交订阅更换。失败时保留既有订阅和覆盖。

## Merge

`merge_overlay(subscription_yaml, overlay_yaml, DefaultPorts) -> RuntimeConfig`

已实现于 `luzeflow-core`，本需求锁定：

1. 只读订阅字符串，不回写。
2. 刷新订阅后仍用同一 overlay 再 merge。

导入失败错误码：`subscription_not_mapping`。

## API

桌面使用 [OpenAPI](../openapi/luzeflow.yaml) 的 `/workbench` 发出 `importFile`、`importUrl` 或 `refresh`。订阅原文与 `GET /config.overlay` 分开。

## 验证

| 阶段 | 步骤 | 期望 |
| --- | --- | --- |
| 现在 | overlay 单测「订阅不被改写」 | 输入字符串不变 |
| 功能 | 导入文件后 `shasum` 对比副本 | 一致或符合已文档化规范化 |
| 功能 | 改端口后再刷新订阅 | overlay 仍在；订阅无 overlay 键 |
