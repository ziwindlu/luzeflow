# 技术选型

状态：已锁定。实现阶段按此执行，不在骨架阶段引入未选中的框架。

## 总原则

- macOS 桌面优先，后续再谈 Win/Linux GUI。
- 内核用官方发行包，不维护 Clash 源码 fork。
- 能纯函数解决的配置逻辑放进 `luzeflow-core`，与网络、特权、GUI 解耦。
- 整包 GPL-3.0-only，依赖许可证必须可与之共存。

## 选型表

| 层 | 选择 | 不选 | 原因 |
| --- | --- | --- | --- |
| 桌面壳 | Tauri 2 + React + TypeScript + Vite | Electron、纯 SwiftUI | 体积小，Rust 控制面可复用，Web UI 便于后续跨平台 |
| 核心语言 | Rust stable | Go 主程序、Node 后端 | 与 helper/sidecar 编排、后续 MITM 栈一致 |
| 内核 | 官方 Clash Meta sidecar | in-tree 编译 mihomo、自研内核 | 跟上游发行节奏，避免 fork 维护；对外只称 Clash Meta |
| GUI 基线 | Clash Verge Rev fork | 独立维护桌面工作台 | 在上游订阅、规则和代理组基础上增加管理功能，保留 Git 历史及 GPL-3.0 许可证 |
| 检视代理 | hudsucker + rcgen | 自研 TLS 终结、reqwest MITM | 现成 MITM 中间件，证书用 rcgen 本地生成 |
| 改写 | 纯函数 URL/Header 匹配 | JS hook、完整脚本引擎 | v1 可审计、可测试；2MB body 上限避免大对象 |
| 系统代理 / TUN | helper + 系统能力，TUN 走内核既有方案 | Network Extension（v2） | v1 先打通系统代理 + TUN，NE 成本放到跨平台之后 |
| 网关 | 指定网卡 DHCP + pf NAT + forwarding | Internet Sharing、自动 bridge0、Wi-Fi 热点 | 行为可控，避免依赖系统共享功能的隐藏拓扑 |
| 控制面 | OpenAPI `127.0.0.1:9780` | 仅 Tauri command、gRPC | GUI/CLI/MCP 共用一份契约 |
| 任务入口 | Makefile | just、cargo-make | 用户指定；CI 与本地同一入口 |
| 前端 lint | Biome | ESLint + Prettier | 单工具覆盖 format/lint |
| OpenAPI lint | Redocly | Spectral 另接一套 | `redocly lint` 足够骨架阶段 |
| YAML | `serde_yaml_ng` | 已停维的 `serde_yaml` | 需要稳定解析/序列化做 overlay 合并 |
| 许可证 | GPL-3.0-only | MIT/Apache 主许可、GPL-3.0-or-later | 整包 copyleft，且不自动升级到后续 GPL |

## Clash Meta sidecar

- 来源：MetaCubeX 官方 GitHub Releases 的 darwin-arm64 / darwin-amd64 产物。
- 本地落点：`third_party/sidecars/`（gitignore）。
- 构建系统只拷贝官方二进制，不编译 `third_party/clash-meta`。
- 用户可见名称保持 Clash Meta。仓库脚本可以出现上游资源文件名，但不把它当作产品名。

## 检视栈

- `hudsucker` 做 HTTP(S) 中间人代理。
- `rcgen` 生成本机 CA 与主机证书。
- 默认关闭，允许列表为空。
- 系统代理与 TUN 把流量导入检视端口 `9782`，而不是在每个应用里做 hook。

## 网关栈（macOS Alpha）

- DHCP 由 helper 在已选以太网或 VLAN 接口上提供，网段为 `192.168.55.0/24`。
- helper 管理 IPv4 forwarding 和专用 pf 锚点，允许网关流量经确认的系统出口或 Tailscale 隧道做 NAT，丢弃被路由到其他接口的网关流量。
- 预览包安装、会话回收和实际客户端验证见 [P09 规格](spec/P09-gateway.md)及[验证矩阵](plan.md#网关验证矩阵)。
- 明确排除：`Internet Sharing`、自动 `bridge0`、创建 AP

## 控制面与客户端

- OpenAPI 是唯一 IPC 契约，见 `docs/openapi/luzeflow.yaml`。
- CLI 与 MCP 后置，但必须走同一端口，不直连 sidecar API。
- sidecar 的 `9090` 仅供 `luzeflowd` 使用，不暴露给 GUI。

## 工程工具链

- Rust：`rust-toolchain.toml` pin stable，`rustfmt` + `clippy -D warnings`
- Node：pnpm workspace，前端 Biome，测试 Vitest
- CI：`macos-latest` + `ubuntu-latest` 跑 `make ci`
- Release workflow 仅 `workflow_dispatch` 占位，v1 再接 universal / notarize
