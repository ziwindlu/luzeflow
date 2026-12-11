# 路线图

## 当前：桌面工作台

- 导入本地 Clash YAML 或 HTTP(S) 链接，支持链接刷新与订阅原文保留
- 编辑和恢复分流规则，切换代理模式和策略组出口
- 启停本机 Clash Meta 内核并显示日志，供应用显式配置本机混合代理
- 接入已安装的 Tailscale，查询状态和设置尾网出口
- 网关 Alpha 已有桌面控制面和 macOS helper。按专用以太网、VLAN、Tailscale 出口的顺序验收。真实客户端的租约、DNS、转发及卸载回收均待[手工验证](plan.md#网关验证矩阵)。

## 工程底座

只做文档、工具链、空壳和纯函数测试。

- 文档：README、LICENSE、AGENTS、CONTRIBUTING、PRIVACY、按需求拆分的 PRD/spec、plan、design、tech-selection、roadmap、references
- OpenAPI 骨架可 lint
- `make refs` 克隆 Clash Meta / Clash Verge Rev / hudsucker
- Cargo workspace + Tauri 空壳
- Makefile 与 GitHub Actions
- overlay 合并、rewrite 规则单测；前端 Vitest 占位

验收：有参考仓时 `make refs` 成功；无参考仓时 `make test` / `make lint` / `make ci` 仍通过。功能实现按 [plan.md](plan.md) 切片顺序，一轮只做一个切片。

## v1 功能

macOS 桌面可用的最小产品。

- 订阅导入与节点选择（订阅原文只读，overlay 保存选择）
- 系统代理与 TUN
- 授权 HTTPS 检视：默认关、允许列表、CA 安装、URL/Header 改写
- [P09 专用 LAN 网关](prd/P09-gateway.md) 在指定接口提供 `192.168.55.0/24` DHCP、pf NAT 和 IPv4 转发。[P19](prd/P19-gateway-vlan.md) 支持 VLAN 入口，[P20](prd/P20-gateway-tailscale.md) 支持复用 Mac 当前的 Tailscale 出口。
- CLI 与 MCP 客户端，均走 `127.0.0.1:9780`

不包含：Win/Linux GUI、JS hook、自动网桥、Wi-Fi 热点、内核 fork。

## v1.x

- 网关流量检视（独立开关，默认关）
- 雷电网桥辅助（仍不自动建 `bridge0` 作为默认拓扑）
- Wi-Fi 共享 / 热点类能力作为显式实验功能

## v2

- Windows / Linux GUI
- Network Extension 路径
- JS hook（若仍需要，必须单独授权，且不能替代允许列表）

## 明确延后

- 云账号、远程配置下发、遥测
- 商业闭源双许可
- 在用户可见文案中使用 mihomo
