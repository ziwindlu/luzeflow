# P12 MCP — Spec

对应 PRD：[prd/P12-mcp.md](../prd/P12-mcp.md)

独立进程或由 daemon 挂载均可，必须：

- 只当 HTTP 客户端访问 9780
- tools 与 OpenAPI 操作对应：`getHealth`、`getVersion`、`getConfig`、`putConfig`、`getInspect`、`putInspect`、`getGateway`、`putGateway`
- 响应不得包含 CA 私钥
- `putInspect({enabled:true, allowedHosts:[]})` 可以调用，工具描述必须写明「空列表不会解密任何主机」
- 没有「清空允许列表并打开检视」的一键工具

默认不把订阅明文整包回给模型。

## 验证

| 阶段 | 步骤 | 期望 |
| --- | --- | --- |
| 现在 | 不实现运行时 | `make ci` 绿 |
| 功能 | 工具列表 | 与 OpenAPI 操作 1:1 |
| 功能 | 检视工具描述 | 写明空列表不解密 |
