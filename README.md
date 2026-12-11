# Luzeflow

macOS 优先的桌面代理工作台，使用官方 **Clash Meta** 内核，通过本地控制面管理订阅、分流规则和代理出口。

## 桌面工作台

1. 在「订阅」粘贴 HTTP/HTTPS 订阅链接，或选择本地 Clash YAML 文件。链接订阅支持手动刷新。
2. 在「概览」启动内核，把需要使用代理的应用或浏览器指向概览显示的本机 HTTP/SOCKS5 地址，默认 `127.0.0.1:7890`。
3. 在「规则」填写域名并选择出站，或搜索一条订阅规则，点「设为自定义」后修改。规则模式下优先匹配自定义规则。在「出站」选择代理模式和代理组出口。
4. 在「DNS」查看当前配置或启用自定义 DNS。可设置常规上游、节点解析、直连解析和域名策略。配置应用于 Clash Meta 内核的域名解析。
5. 在「日志」查看当前进程会话的 Clash Meta 内核日志。
6. 在「Tailscale」查看已安装客户端的状态。登录后可通过该页面选择尾网的在线出口节点，或清除选择。应用该操作会修改当前 Mac 的 Tailscale 出口。

系统代理、TUN 和授权 HTTPS 检视的交付计划见 [路线图](docs/roadmap.md)。

## 手动 IPv4 网关

1. 在登录 Mac 桌面的账户中，从可信的本地检出依次运行 `make setup`、`make sidecar` 和 `make preview-app`。随后在同一终端运行 `sudo make gateway-install`。安装器从预览包校验并安装 helper，将该账户的 UID、包内 `luzeflowd` 和 GUI 的代码签名哈希绑定到这次安装。更新预览后，再执行一次安装命令以更新绑定。
2. 打开这份 `Luzeflow.app` 的「网关」页，确认显示「网关助手已就绪」。要直连下游设备，选择「已有网卡」，指定与上联分开、未配置 IPv4 的专用以太网口。接入交换机时，给下游设备准备独立网段，确保其中只有这一个 DHCP 服务。
3. 要复用以太网布线，先在管理型交换机上把 Mac 所连端口设为携带目标标签，把下游设备端口划入同一 VLAN。在「创建 VLAN」中选择父网卡和 `1` 至 `4094` 的标签。启用后可在「运行接口」查看实际创建的 VLAN。
4. 选择「系统出口」，或先在「Tailscale」页应用一个在线出口节点，再回到「网关」选择「Tailscale 出口」。后者复用 Mac 当前已启用的出口，要求公网 IPv4 和客户端 DNS 均路由到对应的 Tailscale 隧道，且下游网段可从本地访问。路由或隧道失效时网关停止转发，恢复后需重新启用。
5. 按「启用网关」，从下游设备续租并核对地址、DNS 和公网出口 IPv4。DHCP 只服务所选入口，固定网段为 `192.168.55.0/24`，网关为 `192.168.55.1`，租约范围为 `192.168.55.20` 至 `192.168.55.199`（含两端）。默认下发 `1.1.1.1`，也可填写一个 IPv4 DNS 地址。

网关随桌面会话默认关闭。它使用 pf NAT 和 IPv4 forwarding，支持范围限于专用以太网和显式配置的 VLAN，排除自动创建 `bridge0`、Internet Sharing 和 Wi-Fi 热点。更换入口、DNS 或出口前先按「关闭网关」。关闭、退出或会话中断时，helper 回收本次会话的网络改动。

管理员可运行 `sudo make gateway-uninstall` 移除助手。安装位置为 `/Library/Application Support/Luzeflow Gateway`，系统 launchd 标签为 `dev.luzeflow.gateway`，桌面通过 `/var/run/dev.luzeflow.gateway.sock` 连接。升级和卸载均先调用原 helper 恢复网络。恢复失败时，安装器会保留 helper、客户端绑定和 `gateway.json`，处理报错后可重试同一命令。

## 锁定决策

- 桌面应用启动 `luzeflowd`，由它管理 Clash Meta 内核。系统 launchd 单独运行网关 helper。
- 配置为 Clash YAML + Luzeflow overlay；订阅原文不被改写
- 授权 HTTPS 检视默认关闭；走系统代理 + TUN，不做钉死绕过、不做 JS hook
- 网关 v1 是指定网卡上的手动 DHCP（`192.168.55.0/24`）+ pf NAT + forwarding
- 控制面绑定 `127.0.0.1:9780`；CLI 与 MCP 都走它
- 整包许可证为 GPL-3.0-only
- 对外文案使用「Clash Meta 内核」和「授权 HTTPS 检视」

默认端口：mixed `7890`，内核 API `9090`，检视 `9782`。

## 本地入口

Makefile 是本地唯一入口，不用 `just` / `cargo-make`。

```bash
make setup         # 检查 rustc / node / pnpm，并安装 workspace 依赖
make refs          # 浅克隆只读参考仓到 third_party/
make refs-update   # 更新参考仓
make sidecar       # 下载官方 Clash Meta darwin-arm64/amd64 sidecar
make preview-app   # 在 macOS 本机打包桌面预览 .app
sudo make gateway-install    # 从已构建的预览包安装或更新网关助手
sudo make gateway-uninstall  # 恢复网关资源并移除助手
make test          # cargo test --workspace && pnpm test
make lint          # rustfmt / clippy / Biome / OpenAPI lint
make docs          # 确认必需文档存在
make ci            # lint + test
make clean
```

`third_party/` 被 gitignore。没有参考仓时，`make test` / `make lint` / `make ci` 仍须通过。CI 不跑 `make refs`、不下载 sidecar、不构建完整 `.app`。

`make preview-app` 由普通用户运行，输出到 `apps/desktop/src-tauri/target/release/bundle/macos/Luzeflow.app`。预览包使用本地 ad hoc 签名，包含当前架构的 Clash Meta 内核、`luzeflowd` 和 `luzeflow-helper`。Tailscale 使用系统已安装客户端。内核来源见 [参考实现](docs/references.md)。

## 仓库布局

- `crates/luzeflow-core`：纯函数核心（overlay 合并、私有键剥离、rewrite 规则）
- `crates/luzeflow-cli`：CLI crate 占位（二进制后置）
- `crates/luzeflowd`：本地 OpenAPI 控制面、订阅和内核进程管理
- `apps/desktop`：Tauri 2 + React + TypeScript + Vite 桌面工作台
- `docs/`：按需求拆分的 PRD/spec、执行计划、设计、选型、路线图、参考与 OpenAPI 骨架
- `third_party/`：本地只读参考仓与官方 sidecar（不进 git）

## 文档

- [产品需求索引](docs/prd/README.md)
- [工程规格索引](docs/spec/README.md)
- [执行与验证计划](docs/plan.md)
- [设计文档](docs/design.md)
- [技术选型](docs/tech-selection.md)
- [路线图](docs/roadmap.md)
- [参考实现](docs/references.md)
- [OpenAPI 骨架](docs/openapi/luzeflow.yaml)
- [贡献指南](CONTRIBUTING.md)
- [隐私说明](PRIVACY.md)
- [Agent 约定](AGENTS.md)

## 许可证

[GPL-3.0-only](LICENSE)
