# 设计文档

## Clash Verge Rev 桌面 fork

`apps/verge` 中的 Tauri 进程管理订阅配置和一个官方 Clash Meta 内核。系统路由表直接读写 macOS 路由；Tailscale 页面调用用户已安装的客户端。个人网关单独启动 `luzeflowd --gateway-only`，通过会话令牌访问原网关服务，使用助手管理 DHCP、pf 和转发。退出时桌面关闭网关会话，daemon 请求助手回收资源。

下面是原工作台 `apps/desktop` 的设计和后续里程碑。当前 fork 的功能入口与构建方式见[项目说明](../README.md)。

## 目标

Luzeflow 是 macOS 优先的代理工作台：用 Clash YAML 管理节点与规则，用 overlay 保存本地覆盖，并在用户授权后提供 HTTPS 检视和手动 DHCP 网关。控制面是本机 OpenAPI；GUI、CLI、MCP 都是它的客户端。

## 非目标（v1）

- Windows / Linux GUI
- Network Extension
- JS hook、钉死证书绕过
- 自动 `bridge0`、Internet Sharing、Wi-Fi 热点
- 编译或分发 Clash Meta 的 in-tree fork
- 下游品牌使用 mihomo 名称

## 进程模型

```
luzeflow.app          无特权 GUI（Tauri）
        |
        | HTTP 127.0.0.1:9780
        v
luzeflowd             控制面：OpenAPI / 配置 / 检视编排
        |
        +--> Clash Meta sidecar     官方发行包，mixed 7890，API 9090
        |
        +--> luzeflow-helper        launchd 白名单，仅特权网络操作
```

- GUI 不持有特权，不直接改系统代理、pf 或 DHCP。
- `luzeflowd` 拥有配置真相，并决定何时请求 helper。
- helper 只暴露白名单操作：系统代理、pf NAT、IP forwarding、指定网卡 DHCP。
- sidecar 始终是官方 Clash Meta 二进制，不以源码形式编进本仓库。

## 配置模型

1. **订阅 YAML**：用户导入的 Clash 配置原文。磁盘上的订阅副本不被 Luzeflow 改写。
2. **overlay**：本地覆盖层，包含端口、检视开关、网关、改写规则、选中节点等。
3. **运行时配置**：`merge(subscription, overlay)` 后再补默认端口，交给 sidecar。

默认端口：

| 用途 | 端口 |
| --- | --- |
| mixed | 7890 |
| 内核 API | 9090 |
| 授权 HTTPS 检视 | 9782 |
| 控制面 OpenAPI | 9780 |

overlay 字段覆盖订阅中的同名映射键。序列（例如 `proxies`）由 overlay 整段替换，不按索引缝合。缺省端口只写入运行时配置，不回写订阅。

## 授权 HTTPS 检视

- 默认关闭；主机允许列表默认为空。
- 实现选型：`hudsucker` + `rcgen`。
- 流量路径：系统代理 + TUN。检视代理监听 `9782`。
- 用户必须显式安装 CA 并打开检视。
- 不做钉死绕过，不在页面注入 JS。
- rewrite 只匹配 URL / Header；请求或响应 body 超过 2MB 时不改写 body，未命中规则则直通。

## 网关 v1

用户在隔离链路上选择已有以太网口或 [P19 VLAN](prd/P19-gateway-vlan.md)。[P09 helper](spec/P09-gateway.md) 在实际 LAN 接口提供 `192.168.55.0/24` DHCP，经 IPv4 forwarding 和 pf NAT 从已确认的出口转发。默认沿用系统 IPv4 出口，也可选择 [P20 Tailscale 出口](prd/P20-gateway-tailscale.md)。系统路由改走其他接口时，pf 丢弃对应的网关流量。

不自动创建 `bridge0`，不调用 Internet Sharing，不创建 Wi-Fi 热点。雷电网桥辅助和 Wi-Fi 共享放到 v1.x。

## 控制面

OpenAPI 是唯一控制面，绑定 `127.0.0.1:9780`。

第一批只定义骨架：

- `GET /health`
- `GET /version`
- `GET|PUT /config`
- `GET|PUT /inspect`
- `GET|PUT /gateway`

CLI 与 MCP 在后续阶段作为该 API 的客户端，不另做一套配置后端。

## 安全边界

- GUI 无特权。
- helper 最小权限，launchd 启动，操作白名单化。
- 检视 CA 私钥不出本机。
- 控制面不监听公网。
- 订阅原文与 overlay 分离，避免把本地私钥、允许列表或改写规则写回远程订阅。

## 对外文案

- 内核：Clash Meta
- 检视：授权 HTTPS 检视
- 禁止用户可见名称包含 mihomo
