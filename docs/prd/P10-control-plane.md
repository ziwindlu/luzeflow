# P10 控制面是唯一后端

对应规格：[spec/P10-control-plane.md](../spec/P10-control-plane.md)  
计划切片：[plan.md](../plan.md) 切片 1

## 故事

GUI、CLI、MCP 看到的是同一份配置和同一组开关。

## 验收

- 三者都访问 `http://127.0.0.1:9780`
- 不把 sidecar `9090` 暴露给 GUI / CLI / MCP
- `GET /health`、`GET /version`、`GET|PUT /config`、`GET|PUT /inspect`、`GET|PUT /gateway` 为 v1 最小契约
- PUT 非法输入返回 400，不部分写入
- 控制面只绑 loopback

## 本需求不做

- 公网监听、跨用户认证
- 第二套配置后端
- 把 CA 私钥放进 API 响应

## 依赖

- 机器契约：[openapi/luzeflow.yaml](../openapi/luzeflow.yaml)
- 各资源的业务语义见 P2–P9

## 验证

当前骨架：`redocly lint docs/openapi/luzeflow.yaml`。功能阶段：loopback 绑定、非法 PUT 不落盘。
