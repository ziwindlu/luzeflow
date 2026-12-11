# P4 端口与 overlay — Spec

对应 PRD：[prd/P04-ports-overlay.md](../prd/P04-ports-overlay.md)

## Merge 语义

函数：`merge_overlay(subscription_yaml, overlay_yaml, DefaultPorts) -> RuntimeConfig`

已实现于 `luzeflow-core`，v1 必须保持：

1. 只读订阅字符串，不回写。
2. Overlay 顶层键覆盖订阅同名键。
3. 序列整段替换，不按索引缝合。
4. 缺 `mixed-port` → 默认 `7890`。
5. 缺 `external-controller` → `127.0.0.1:<kernel_api>`。
6. 缺 `inspect-port` → 默认 `9782`。
7. 默认端口只出现在返回的运行时 YAML。

`RuntimeConfig`：`yaml`、`mixed_port`、`kernel_api_port`、`inspect_port`。

## 剥离

交给 sidecar 前删除（若存在）：`inspect`、`inspect-port`、`system-proxy`、`gateway`、`selected-proxy`、`user-rules`。

留给内核：`mixed-port`、`external-controller`、`mode`、`proxies`、`proxy-groups`、`rules`。工作台剥离订阅的 `tun` 块。只有 [P06](P06-tun.md) 的本机会话授权和资源校验通过后，daemon 才生成对应的 `tun` 运行时字段。剥离不得反向写 overlay。

桌面自定义规则的运行时顺序见 [P17](P17-routing-rules.md)。

未识别顶层键仍参与 merge，以便覆盖 Clash 字段。

## 端口占用

控制面 9780 被占用：启动失败，GUI 显示错误，v1 不做 `control-port`。错误码 `port_in_use`。

## 验证

| 阶段 | 步骤 | 期望 |
| --- | --- | --- |
| 现在 | `cargo test -p luzeflow-core` | 覆盖、序列替换、默认端口、非 mapping 拒绝 |
| 功能 | 缺端口订阅 merge 后读磁盘订阅 | 无新端口字段 |
| 功能 | overlay 指定 mixed-port | runtime 与 API 一致 |
