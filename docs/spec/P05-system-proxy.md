# P5 系统代理 — Spec

对应 PRD：[prd/P05-system-proxy.md](../prd/P05-system-proxy.md)

## 启用与目标

- daemon 确认已导入订阅、Clash Meta 内核已启动且该内核的 mixed 监听可用后，才接受开启请求。P05 将 HTTP/HTTPS 指向 `127.0.0.1:<mixedPort>`（默认 `7890`）。遵循系统代理的应用经 mixed 使用当前出站策略。
- [P07](P07-inspect.md)接入后，授权 HTTPS 检视启用且监听就绪时切到 `127.0.0.1:<inspectPort>`（默认 `9782`），停用检视时切回已就绪的 mixed。切换目标沿用接管会话，在核对当前字段仍归本会话且符合最近写入值后更新目标，保留首次接管前的原值。

## 服务选择与接管条件

- helper 通过授权的 `SCPreferences` 会话处理 `set_system_proxy { host, port }` 和 `restore_system_proxy`。`host` 固定为 `127.0.0.1`，`port` 仅限预期的本地监听。部署和 IPC 见[共享规格](README.md)。
- 按活动网络位置 ID 和该位置内可唯一确认的主用 service ID 定位。IPv4 与 IPv6 的主用服务不同时视为无法唯一确定，拒绝接管。主用服务（如 Wi-Fi 切至有线）或网络位置变化时，按会话记录恢复原服务，接管新服务需要用户重新开启。
- 检查目标服务的持久设置和系统生效设置。已有的可写手动 HTTP/HTTPS 代理按下方规则保存并临时替换。PAC、WPAD 或管理限制使 HTTP/HTTPS 的生效目标或恢复权限无法确认时，拒绝接管。保留 SOCKS、代理例外列表与其他协议设置。

## 提交与恢复

1. 首次接管在 `SCPreferences` 锁内重读服务身份和设置，重新检查接管条件。写前按 [P13](P13-shutdown.md) 持久化恢复记录，以位置 ID 和 service ID 定位，保存 HTTP 和 HTTPS 各自的启用位、主机、端口原值（含键缺失）、预期写入值与操作进度。
2. 在锁内暂存两个协议的变更，经一次 `SCPreferencesCommitChanges` 提交持久配置。随后调用 `SCPreferencesApplyChanges` 请求生效。回读确认主用服务和 HTTP/HTTPS 的持久及生效设置均符合预期，再报告开启成功。提交、应用或回读失败时，转入同一恢复流程。
3. 恢复时按记录定位原位置与服务，在锁内逐协议核对启用位、主机和端口。仅在整组仍由本会话拥有、匹配记录的写入值且允许恢复时还原整组，删除原先缺失的键。崩溃时提交结果可能尚未记录，按写前记录对比当前持久及生效值再判断归属。保留用户或网管改动过的整组并报告冲突。可恢复的组一次提交并请求生效。原服务仍活动时回读持久及生效设置，已切走时核验其持久设置。重试时，持久设置已是原值的组只需补做必要的生效和回读校验。
4. 用户手动关闭与 P13 的正常关闭、异常回收共用上述恢复流程。无法核验写入归属、原服务或恢复结果时保留记录供重试。各组均已确认恢复或由外部接管后清除本次接管的恢复记录。

## 工作台状态

沿用[工作台契约](README.md#p05-和-p06-工作台契约)中的 `setSystemProxy { enabled }` 和 `systemProxy.state`。只有当前服务的 HTTP/HTTPS 均已指向就绪监听且确认由本会话接管，才显示 `on`。发现外部变更时按上述归属规则尝试恢复。

待批准、授权明确被拒、已有代理冲突或开启失败且已确认还原时，若确认无待恢复设置，状态为 `off` 并显示原因。无法确认写入或生效结果，以及恢复失败时，状态为 `recoveryRequired` 并保留错误及待恢复记录。

## 验证

| 阶段 | 步骤 | 期望 |
| --- | --- | --- |
| 当前文档阶段 | `make docs` | P05 的 PRD 和规格文件齐全 |
| 功能阶段 CI | 用监听与 `SCPreferences` 替身覆盖前置条件、已有手动代理恢复、冲突拒绝、审批拒绝、提交/应用/回读失败、切换、外部改动及崩溃重试 | 验证状态与恢复规则，替身只操作测试数据 |
| 功能阶段手工 | 在授权测试 Mac 验证 HTTP/HTTPS 生效与应用流量，核对拒绝接管、Wi-Fi/有线和位置切换、停止内核、退出及 P13 异常回收 | 对照 macOS 系统设置确认生效值和恢复结果，核对外部改动保留与失败提示 |

## Apple 资料

[SCPreferences 授权会话](https://developer.apple.com/documentation/systemconfiguration/scpreferencescreatewithauthorization%28_%3A_%3A_%3A_%3A%29) · [提交](https://developer.apple.com/documentation/systemconfiguration/scpreferencescommitchanges%28_%3A%29) · [应用](https://developer.apple.com/documentation/systemconfiguration/scpreferencesapplychanges%28_%3A%29) · [macOS 代理设置](https://support.apple.com/en-us/guide/mac-help/mchlp2591/mac)
