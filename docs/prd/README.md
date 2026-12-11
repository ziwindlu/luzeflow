# Luzeflow 产品需求索引

状态：v1 产品合同按需求拆分。每个 `Pxx` 一份 PRD，对应一份 [spec](../spec/README.md)。共享原则只写在本页，避免第二份巨型合同。

实现顺序与验证步骤见 [plan.md](../plan.md)。设计背景见 [design.md](../design.md)。

若与实现冲突：先改代码或先改对应 `Pxx` 文档，禁止 silently 扩大范围。

## 产品一句话

Luzeflow 是 macOS 优先的本地代理工作台：用 Clash YAML 管节点和规则，用 overlay 保存本机覆盖，并在用户授权后提供 HTTPS 检视和手动 DHCP 网关。GUI、CLI、MCP 都只打本机 OpenAPI。

## 问题

现有 Clash 桌面客户端常把订阅原文、本机端口、检视证书和网关拓扑混在一份配置里：

1. 订阅一更新，本机端口、选中节点、检视开关被冲掉或被写回远端。
2. HTTPS 解密要么没有，要么默认过宽。
3. 分享出口时容易滑向 Internet Sharing、自动 `bridge0` 或 Wi-Fi 热点。

## 目标用户

| 角色 | 场景 | 成功标准 |
| --- | --- | --- |
| macOS 个人用户 | 本机走代理，偶尔看某个 HTTPS 站点 | 能导入订阅、选节点、开系统代理/TUN；检视默认关 |
| 开发 / 逆向排查 | 对少数主机做授权 HTTPS 检视和改写 | 必须先装 CA、打开检视、把主机加入允许列表 |
| 旁路设备出口 | 让隔离网络的设备经 Mac 上网 | 专用以太网口或隔离 VLAN 获得 `192.168.55.0/24` DHCP 和 IPv4 转发 |

v1 不服务：Windows/Linux 桌面、JS hook、钉死证书绕过、一键 Wi-Fi 共享。

## 产品原则

1. **本地优先**：控制面只绑 `127.0.0.1:9780`。无账号、无遥测、无云同步。
2. **订阅只读**：磁盘上的订阅 YAML 不被 Luzeflow 改写；本机状态进 overlay。
3. **最小授权**：检视默认关，允许列表默认空。未授权主机不解密。
4. **无特权 GUI**：`luzeflow.app` 不改系统代理、pf、DHCP；特权只走 `luzeflow-helper` 白名单。
5. **官方内核**：数据面只用官方 Clash Meta 发行包 sidecar，不维护 in-tree fork。
6. **文案约束**：对外只说「Clash Meta 内核」和「授权 HTTPS 检视」。用户可见名称禁止出现 mihomo。
7. **整包 GPL-3.0-only**。

## 需求一览

| ID | PRD | Spec | 一句话 |
| --- | --- | --- | --- |
| P1 | [首次启动](P01-first-launch.md) | [spec](../spec/P01-first-launch.md) | 打开 App 看到本机工作台，控制面可 health |
| P2 | [导入订阅](P02-subscription.md) | [spec](../spec/P02-subscription.md) | 订阅原文只读，overlay 不被刷新冲掉 |
| P3 | [节点与模式](P03-nodes-mode.md) | [spec](../spec/P03-nodes-mode.md) | 选节点、切 rule/global/direct，只写 overlay |
| P4 | [端口与 overlay](P04-ports-overlay.md) | [spec](../spec/P04-ports-overlay.md) | 默认端口可工作，overlay 覆盖同名键 |
| P5 | [系统代理](P05-system-proxy.md) | [spec](../spec/P05-system-proxy.md) | helper 开关系统代理，退出可恢复 |
| P6 | [TUN](P06-tun.md) | [spec](../spec/P06-tun.md) | 官方 Clash Meta TUN，失败不假装已开 |
| P7 | [授权 HTTPS 检视](P07-inspect.md) | [spec](../spec/P07-inspect.md) | 默认关、空允许列表、显式 CA |
| P8 | [Rewrite](P08-rewrite.md) | [spec](../spec/P08-rewrite.md) | URL/Header/body 改写，2MB 上限 |
| P09 | [专用 LAN DHCP 网关](P09-gateway.md) | [spec](../spec/P09-gateway.md) | 手动选择专用以太网口，提供 `192.168.55.0/24` DHCP 和 IPv4 转发 |
| P10 | [控制面](P10-control-plane.md) | [spec](../spec/P10-control-plane.md) | GUI/CLI/MCP 只打 `127.0.0.1:9780` |
| P11 | [CLI](P11-cli.md) | [spec](../spec/P11-cli.md) | 命令行客户端，不直连 sidecar |
| P12 | [MCP](P12-mcp.md) | [spec](../spec/P12-mcp.md) | Agent 工具面映射 OpenAPI |
| P13 | [退出与崩溃](P13-shutdown.md) | [spec](../spec/P13-shutdown.md) | 退出回收代理/TUN/网关，崩溃可清理 |
| P14 | [隐私与许可](P14-privacy-license.md) | [spec](../spec/P14-privacy-license.md) | 无遥测、GPL-3.0-only、保留上游作者与源码来源 |
| P15 | [内核日志](P15-kernel-logs.md) | [spec](../spec/P15-kernel-logs.md) | 查看和筛选近期代理日志 |
| P16 | [Mac Tailscale 出口](P16-tailscale-exit.md) | [spec](../spec/P16-tailscale-exit.md) | 用已安装客户端管理 Mac 本机的尾网出口 |
| P17 | [分流规则](P17-routing-rules.md) | [spec](../spec/P17-routing-rules.md) | 表单新增自定义规则，订阅规则独立展示 |
| P18 | [DNS 配置](P18-dns.md) | [spec](../spec/P18-dns.md) | 查看内核 DNS 来源，独立配置本地覆写 |
| P19 | [网关 VLAN](P19-gateway-vlan.md) | [spec](../spec/P19-gateway-vlan.md) | 显式选择以太网父口与 802.1Q 标签，为独立 VLAN 提供网关 |
| P20 | [网关 Tailscale 出口](P20-gateway-tailscale.md) | [spec](../spec/P20-gateway-tailscale.md) | 让下游转发流量可选 Mac 当前的 Tailscale 出口 |
| P21 | [系统路由表](P21-system-routes.md) | [spec](../spec/P21-system-routes.md) | 查看系统路由并管理应用创建的 IPv4 静态路由 |
| P22 | [多级代理](P22-proxy-chains.md) | [spec](../spec/P22-proxy-chains.md) | 按跳编排、应用和清除代理链 |

## v1 必须有 / 明确不做

必须有：P1–P14。

网关 Alpha 按 P09 专用以太网、P19 VLAN、P20 Tailscale 出口依次验收。自动化覆盖与待执行的真机步骤见[网关验证矩阵](../plan.md#网关验证矩阵)。

明确不做：Windows/Linux GUI、Network Extension、JS hook、钉死绕过、自动 `bridge0`、Internet Sharing、Wi-Fi 热点、内核 fork、云账号/遥测、用户可见 mihomo、网关流量检视（v1.x）、默认雷电网桥。

后续：v1.x 网关检视 / 雷电网桥辅助 / 实验性 Wi-Fi 共享；v2 Win/Linux GUI、Network Extension、单独授权的 JS hook。

## 文案

| 场景 | 使用 | 禁止 |
| --- | --- | --- |
| 内核 | Clash Meta 内核 | mihomo、自研内核 |
| 解密 | 授权 HTTPS 检视 | 用户主文案写 MITM、一键解密全部 HTTPS |
| 网关 | 手动 DHCP 网关 | Internet Sharing、热点、自动网桥 |
| 产品名 | Luzeflow | 其他项目名塞进窗口标题 |

仓库内部为匹配上游资源可以出现 `mihomo-darwin-arm64-<tag>.gz`。这不属于用户可见文案。

## 非功能

| ID | 需求 |
| --- | --- |
| N1 | macOS 优先；v1 交付 Apple Silicon，sidecar 同时准备 darwin-arm64 与 darwin-amd64 |
| N2 | 控制面仅 loopback |
| N3 | GUI 无特权；helper 白名单 + launchd |
| N4 | 配置、日志、CA 只落本机数据目录 |
| N5 | overlay 合并与 rewrite 必须有纯函数测试；DHCP/pf/TUN/helper 单测放到功能阶段 |
| N6 | 本地入口仍是 Makefile；CI 不下载 sidecar、不克隆 `third_party/`、不打完整 `.app` |
| N7 | 启动后控制面 health 在数秒内可用（开发机，无订阅也可） |
| N8 | body 改写内存上限 2MB |

## GUI 信息架构（跨需求）

原工作台的窗口分组如下。当前 fork 使用上游导航并加入五个管理入口。

1. 概览：内核、混合端口、系统代理、TUN、检视、网关
2. 订阅：名称/来源、更新时间、导入/刷新、只读预览
3. 节点：列表、选中；延迟测试可后置
4. 授权 HTTPS 检视：开关、CA、允许列表、rewrite
5. 网关页显示 helper 状态、网卡或 VLAN、`192.168.55.0/24`、DNS、出口及开关
6. 关于：版本、Clash Meta sidecar 版本、许可证、隐私

空状态、错误、权限请求必须可见。细节验收落在各 `Pxx`。

## v1 发布成功标准

1. P1–P14 均可按各 PRD 验收复现
2. 用户可见文案无 mihomo
3. 导入后改 overlay / 开检视 / 开网关，订阅业务内容仍一致
4. 检视默认关且空允许列表时，目标站点仍是原证书
5. 网关仅在选中的专用以太网口或隔离 VLAN 提供 DHCP，并可按会话回收
6. CLI 与 GUI 对同一开关读写一致
7. `PRIVACY.md` 与 GPL-3.0-only 仍成立
