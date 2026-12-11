# P1 首次启动 — Spec

对应 PRD：[prd/P01-first-launch.md](../prd/P01-first-launch.md)

## 启动顺序

1. App 启动。若 `luzeflowd` 未在 `127.0.0.1:9780` 监听，由 App 拉起 daemon（同一用户）。
2. Daemon 加载数据目录：订阅原文（若有）、overlay、CA 材料。
3. Daemon 提供 OpenAPI。此时 sidecar 可以尚未启动。
4. 仅当用户打开「代理工作」相关开关时，daemon 才 merge 并启动 sidecar。
5. 检视 / 网关仅在其开关与前置条件满足时启动。

无订阅、全关 overlay 时，GUI 必须渲染空状态，而不是内核错误页。

## API

`GET /health` → 200 `{ "status": "ok" }` 只表示 daemon 可服务，不表示 sidecar / 检视 / helper 健康。

`GET /version`：

- `luzeflow`：本软件版本，如 `0.1.0`
- `kernel`：必须以 `Clash Meta` 开头，例如 `Clash Meta 1.19.30`。禁止只返回 `mihomo`。

## GUI

`apps/desktop`：Tauri 2 + React + TS + Vite。

- 无 sidecar 逻辑、无 pf、无证书生成
- 状态来自 OpenAPI；v1 轮询即可，间隔 ≤ 2s
- 窗口标题 `Luzeflow`
- 不复制 Clash Verge Rev 源码
- 9780 占用或 daemon 拉起失败：窗口内错误，错误码 `port_in_use` 或可见 message

## 验证

| 阶段 | 步骤 | 期望 |
| --- | --- | --- |
| 现在 | `make ci` | 空壳与单测绿 |
| 功能 | 冷启动无订阅 | 空状态；`curl -sS http://127.0.0.1:9780/health` 为 ok |
| 功能 | 文案扫描窗口 | 有 Clash Meta，无 mihomo |
