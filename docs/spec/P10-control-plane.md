# P10 控制面 — Spec

对应 PRD：[prd/P10-control-plane.md](../prd/P10-control-plane.md)

机器契约：[openapi/luzeflow.yaml](../openapi/luzeflow.yaml)。实现可加字段，下列行为硬约束。

## 绑定与安全

- 只绑 `127.0.0.1:9780`
- 随 App 启动的桌面 daemon 校验 `desktopSession` Bearer 令牌。缺失或失效时返回 401。
- 独立 `ControlPlane::bind` 测试服务提供无特权的测试路由。
- 不把 CA 私钥放进任何响应
- GUI/CLI/MCP 禁止直连 sidecar `9090`

## 资源行为

### `GET /health`

200 `{ "status": "ok" }` = daemon 可服务。

### `GET /version`

见 P1。`kernel` 必须以 `Clash Meta` 开头。

### `GET /config` / `PUT /config`

`GET`：

```json
{
  "mixedPort": 7890,
  "kernelApiPort": 9090,
  "inspectPort": 9782,
  "overlay": { }
}
```

`overlay` 是当前 overlay 的 JSON 化，不得塞入订阅原文。

`PUT` 用 `ConfigUpdate.overlay` **整文档替换** overlay（不是深层数组缝合）。成功立刻落盘，并按需热加载 sidecar。非法输入 400 `invalid_overlay`，磁盘保持旧 overlay。

v1 先 GET 再 PUT。若以后改 JSON Merge Patch，必须另开文档。

### `GET|PUT /inspect`

见 P7。

### `GET|PUT /gateway`

桌面授权后可读取状态和请求启停。请求和状态字段见 [P09](P09-gateway.md#控制面)。网关 VLAN 与转发出口见 [P19](P19-gateway-vlan.md) 和 [P20](P20-gateway-tailscale.md)。

## 验证

| 阶段 | 步骤 | 期望 |
| --- | --- | --- |
| 现在 | `redocly lint` | OpenAPI 骨架可 lint |
| 功能 | 绑定地址 | 仅 127.0.0.1 |
| 功能 | 非法 PUT | 400，磁盘未改 |
| 功能 | GUI 与 CLI 各 GET | 同一 overlay |
