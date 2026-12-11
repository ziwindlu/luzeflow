# Luzeflow 工程规格索引

状态：v1 工程合同按需求拆分。产品范围以 [prd/README.md](../prd/README.md) 为准。每个 `Pxx` 一份 spec。

配套：[design.md](../design.md)、[tech-selection.md](../tech-selection.md)、[openapi/luzeflow.yaml](../openapi/luzeflow.yaml)、[plan.md](../plan.md)。

## 规范优先级

1. 各 PRD 的 v1 范围与非目标
2. 对应 `Pxx` spec + 本页共享约束
3. `docs/openapi/luzeflow.yaml`
4. `docs/design.md` / `docs/tech-selection.md`
5. 当前代码

OpenAPI 骨架可在实现控制面时扩展字段，但不得删减 PRD 已要求的资源，不得把监听地址改成非 loopback。

## 桌面 fork

`apps/verge` 管理订阅、策略组、自定义规则与 Clash Meta 内核。系统路由表和 Tailscale 通过本地 Tauri 命令访问 macOS 和已安装的客户端；网关通过专用进程访问 `/gateway`。下方控制面与 overlay 图描述 `apps/desktop` 原工作台和 CLI、MCP 里程碑。

## 原工作台系统上下文

```
用户 / Agent
    | GUI (luzeflow.app)   CLI   MCP
    |          \            |    /
    |           \           |   /
    |            v          v  v
    |         HTTP 127.0.0.1:9780
    |                   |
    |                   v
    |              luzeflowd
    |             /    |     \
    |   Clash Meta   inspect   luzeflow-helper
    |   sidecar      :9782     (launchd)
    |   mixed:7890             系统代理 / pf / DHCP / forwarding
    |   api:9090
    v
本机数据目录（订阅原文、overlay、CA、日志）
```

- GUI、CLI、MCP **禁止**直连 sidecar `9090`。
- `luzeflowd` 是配置真相。
- helper 无配置真相，只执行白名单动作。

## 进程与权限

| 进程 | 身份 | 职责 | 禁止 |
| --- | --- | --- | --- |
| `luzeflow.app` | 普通用户 | Tauri GUI，只做 OpenAPI 客户端与展示 | 改系统代理、写 pf、配 DHCP、读 sidecar API、自己加载内核 sidecar |
| `luzeflowd` | 普通用户 | OpenAPI、订阅/overlay、merge、拉起 sidecar、编排检视、请求 helper | 自己执行需要 root 的 pf/DHCP/系统代理 |
| `luzeflow-helper` | launchd、最小特权 | 系统代理、pf NAT、IPv4 forwarding、网关 DHCP 与 VLAN、查询网卡 | 改订阅、生成 CA、解密 TLS、下载订阅 |
| Clash Meta sidecar | 普通用户子进程 | 代理数据面、TUN | 被 GUI 直接调用；源码编进本仓库 |
| 检视代理 | daemon 内或并列用户进程 | `hudsucker` + `rcgen`，监听 9782 | 默认启动；对非允许列表主机解密；JS hook；钉死绕过 |

通用 helper 策略列出 `list_interfaces`、`set_system_proxy`、`restore_system_proxy`、`enable_gateway`、`disable_gateway`、`status`。网关 Alpha 的 socket 接收 `status`、`enable_gateway` 和 `disable_gateway`。daemon 枚举接口、持有活动会话，断开时 helper 回收资源。

[P09 网关 Alpha](P09-gateway.md#alpha-安装与会话) 的管理员安装仅适用于本机预览包。先在项目根目录运行 `make preview-app`，再运行 `sudo make gateway-install`。helper 校验 UID 和 daemon、桌面程序的 CDHash。重新构建 App 后须再次运行安装命令，卸载使用 `sudo make gateway-uninstall`。

P05 的部署候选是随 App 签名的 `SMAppService` LaunchDaemon，由管理员在 macOS 中批准。该 API 从 macOS 13 开始提供。进入功能阶段后先用开发签名验证注册、拒绝、撤销和重启恢复，并确认支持的系统范围。daemon 与 helper 的候选传输为本机 XPC，按指定代码签名要求和已认证会话校验调用方。helper 仅接收固定动作及受限参数。P06 的特权动作在官方内核的普通用户数据路径验证后再纳入白名单。

[Apple Service Management 注册规则](https://developer.apple.com/documentation/servicemanagement/smappservice/register%28%29) · [Apple XPC 对端代码签名要求](https://developer.apple.com/documentation/xpc/xpc_connection_set_peer_code_signing_requirement%28_%3A_%3A%29)

## P05 和 P06 工作台契约

功能阶段在已认证的 `POST /workbench` 增加 `setSystemProxy` 和 `setTun`，各接收布尔字段 `enabled`。用现有工作台操作队列协调开关、停止、订阅刷新和内核重载。概览在请求未完成时显示处理中。

`GET /workbench` 和成功更新的快照分别返回 `systemProxy`、`tun`。各项包含 `state` 及可选 `message`。`off` 表示本会话对应资源未启用或已确认回收，`on` 表示目标资源及流量入口通过核对，`recoveryRequired` 表示状态待确认或回收。请求失败时保留可核对的工作台状态并提供错误，GUI 重新读快照。

新会话首先按 [P13](P13-shutdown.md) 检查遗留设置，两项功能均需用户主动开启。控制面只在系统操作得到确认后才同步 `system-proxy.enable` 或 `tun.enable`。订阅及常规配置更新沿用原有剥离、合并和验证路径，两项开关独立于出站策略 `mode`。OpenAPI 随各功能接入更新。

## 数据目录

实现可选用 `~/Library/Application Support/Luzeflow/`：

| 逻辑名 | 内容 | 可变性 |
| --- | --- | --- |
| `subscriptions/current.yaml` | 当前订阅原文 | 仅用户导入/刷新时整体替换 |
| `overlay.yaml` | 本机覆盖 | daemon 读写 |
| `ca/root.key` `ca/root.crt` | 检视 CA | 本机生成，永不进订阅 |
| `logs/` | 本地日志 | 可轮转 |
| `state.json` | 运行态缓存（可选） | 不得成为第二真相 |

禁止把 CA 私钥写入 overlay。禁止把 overlay 写进订阅文件。

## 端口

| 名称 | 默认 | 绑定 | 谁监听 |
| --- | --- | --- | --- |
| 控制面 | 9780 | `127.0.0.1` only | `luzeflowd` |
| mixed | 7890 | 不得无故改到公网管理口 | sidecar |
| 内核 API | 9090 | loopback，建议 `127.0.0.1:9090` | sidecar，仅 daemon |
| 检视 | 9782 | v1 建议 `127.0.0.1:9782` | 检视代理 |

9780 被占用：启动失败，不得悄悄改端口。

## Overlay 键（共享）

```yaml
mixed-port: 7890
external-controller: 127.0.0.1:9090
inspect-port: 9782
mode: rule            # rule | global | direct
selected-proxy: ""
user-rules: []
tun:
  enable: false
system-proxy:
  enable: false
inspect:
  enable: false
  allowed-hosts: []
  rewrites: []
gateway:
  enable: false
  interface-name: ""
  subnet: 192.168.55.0/24
  vlan-id: null
  egress: internet
  dns-server: 1.1.1.1
```

未识别顶层键仍须原样参与 merge。网关偏好写入 overlay，启用状态由桌面会话持有，见 [P09](P09-gateway.md)。其他细节见 [P04](P04-ports-overlay.md)、[P08](P08-rewrite.md)、[P17](P17-routing-rules.md)、[P18](P18-dns.md)。

## 错误码

API 错误体：`{ "message": "..." }`。尽快扩展 `code`：

| code | 何时 |
| --- | --- |
| `invalid_overlay` | merge/解析失败 |
| `subscription_not_mapping` | 导入失败 |
| `ca_not_trusted` | 检视无法启用 |
| `interface_required` | 网关未选网卡 |
| `subnet_unsupported` | 不是 `192.168.55.0/24` |
| `helper_failed` | 特权操作失败 |
| `port_in_use` | 9780/7890/9782 冲突 |
| `kernel_unavailable` | sidecar 未运行或版本不可用 |

GUI 展示 `message`。

## Sidecar

- 官方 GitHub Releases：`mihomo-darwin-arm64-<tag>.gz` / `mihomo-darwin-amd64-<tag>.gz`
- 本地落点：`third_party/sidecars/clash-meta-darwin-*`（gitignore）
- 运行时产品名仍为 Clash Meta
- 不编译 `third_party/clash-meta`

## 测试分层

现在必须绿：overlay merge、rewrite 纯函数、前端 Vitest 占位、OpenAPI lint。

功能阶段再补：daemon OpenAPI 400/409、helper 白名单拒绝、各 PRD 手工 e2e。CI 继续 `make ci` = lint + 单测；不跑 `make refs`、不下 sidecar、不打 `.app`。

网关自动化使用 DHCP 报文、接口清单、pf 规则文本及 Unix socket 替身。实际租约、VLAN 隔离、Tailscale 客户端出口和管理员回收待[真机验收](../plan.md#网关验证矩阵)。

## 需求对照

| PRD | Spec |
| --- | --- |
| P1 | [P01-first-launch.md](P01-first-launch.md) |
| P2 | [P02-subscription.md](P02-subscription.md) |
| P3 | [P03-nodes-mode.md](P03-nodes-mode.md) |
| P4 | [P04-ports-overlay.md](P04-ports-overlay.md) |
| P5 | [P05-system-proxy.md](P05-system-proxy.md) |
| P6 | [P06-tun.md](P06-tun.md) |
| P7 | [P07-inspect.md](P07-inspect.md) |
| P8 | [P08-rewrite.md](P08-rewrite.md) |
| P09 | [P09-gateway.md](P09-gateway.md) |
| P10 | [P10-control-plane.md](P10-control-plane.md) |
| P11 | [P11-cli.md](P11-cli.md) |
| P12 | [P12-mcp.md](P12-mcp.md) |
| P13 | [P13-shutdown.md](P13-shutdown.md) |
| P14 | [P14-privacy-license.md](P14-privacy-license.md) |
| P15 | [P15-kernel-logs.md](P15-kernel-logs.md) |
| P16 | [P16-tailscale-exit.md](P16-tailscale-exit.md) |
| P17 | [P17-routing-rules.md](P17-routing-rules.md) |
| P18 | [P18-dns.md](P18-dns.md) |
| P19 | [P19-gateway-vlan.md](P19-gateway-vlan.md) |
| P20 | [P20-gateway-tailscale.md](P20-gateway-tailscale.md) |
| P21 | [P21-system-routes.md](P21-system-routes.md) |
| P22 | [P22-proxy-chains.md](P22-proxy-chains.md) |
