# Luzeflow

Luzeflow 是基于 Clash Verge Rev 的 macOS 桌面代理客户端。订阅、节点、连接和日志沿用上游工作台，官方 Clash Meta 内核随应用打包。桌面源码在 `apps/verge`，基线为上游 `dev` 提交 `82d76113f28ebccaa29b98379c49e2bfedebf45a`。[上游仓库](https://github.com/clash-verge-rev/clash-verge-rev) · [Luzeflow fork](https://github.com/ziwindlu/luzeflow)

## 桌面入口

| 入口 | 可执行的操作 |
| --- | --- |
| 系统路由表 | 查看和刷新 macOS IPv4、IPv6 路由。指定目标 CIDR 和下一跳，经系统授权添加 IPv4 静态路由，或删除本应用创建的记录。 |
| Tailscale | 读取本机已安装客户端的连接状态、地址和出口节点。选择在线节点或清除选择，应用后回读这台 Mac 的系统出口。 |
| 多级代理 | 为当前订阅保存命名方案。在全局或规则模式选择策略组，按入口到出口排列节点，应用、核对或清除链路。 |
| 自定义规则 | 在当前订阅的规则编辑器中添加、修改、排序和删除规则。规则保存在关联的规则文件，订阅刷新后可继续使用。 |
| 个人网关 | 管理已有雷电网桥、专用网卡或 VLAN 的 DHCP、NAT、DNS、userspace 分流与常驻服务。可发布系统 Tailscale 出口、子网和 Serve。 |

首次使用代理时，在「订阅」导入配置，从「代理」选择出口。默认 mixed 端口为 `7890`。桌面经本机 IPC 管理内核，手动启用内核 TCP API 时默认使用 `127.0.0.1:9090`。网关页面按需启动 `luzeflowd --gateway-only`，通过有会话鉴权的 `127.0.0.1:9780` 管理网关。

## 从源码运行

在 macOS 上安装 Xcode 命令行工具、Rust、Node.js 和 pnpm 后，从仓库根目录运行：

```sh
make setup
make sidecar
make preview-app
```

预览包位于 `apps/verge/target/release/bundle/macos/Luzeflow.app`。首次打开时按 macOS 提示移至「应用程序」。构建会校验本机架构的内核、网关程序和地理数据库，然后为应用进行本机签名。该预览使用普通用户权限运行代理内核，上游特权内核服务校验上游的应用标识。个人网关使用下面单独安装的 Luzeflow 助手。

从原版工作台切换时先退出原版，让出 `127.0.0.1:9780`。如果这个端口仍在使用，个人网关会报告端口占用。

## 手动 IPv4 网关（v1）

1. 在登录 Mac 桌面的账户中，从可信的本地检出依次运行 `make setup`、`make sidecar` 和 `make preview-app`。随后在同一终端运行 `sudo make gateway-install`。安装器从预览包校验并安装 helper，将该账户的 UID、包内 `luzeflowd` 和 GUI 的代码签名哈希绑定到这次安装。更新预览后，再执行一次安装命令以更新绑定。
2. 打开这份 `Luzeflow.app` 的「个人网关」页，确认显示「网关助手已就绪」。要直连下游设备，选择「已有网卡」，指定与上联分开、未配置 IPv4 的专用以太网口。接入交换机时，给下游设备准备独立网段，确保其中只有这一个 DHCP 服务。
3. 要复用以太网布线，先在管理型交换机上把 Mac 所连端口设为携带目标标签，把下游设备端口划入同一 VLAN。在「创建 VLAN」中选择父网卡和 `1` 至 `4094` 的标签。启用后可在「运行接口」查看实际创建的 VLAN。
4. 选择「系统出口」，或在「个人网关」的「系统 Tailscale 出口」中选择在线节点并点击「应用到此 Mac」，再选「沿用系统 Tailscale 出口」。也可以沿用已在系统客户端选好的节点。网关要求公网 IPv4 和客户端 DNS 均路由到对应的 Tailscale 隧道，且下游网段可从本地访问。路由或隧道失效时网关停止转发，恢复后需重新启用。
5. 按「启用网关」，从下游设备续租并核对地址、DNS 和公网出口 IPv4。DHCP 只服务所选入口，固定网段为 `192.168.55.0/24`，网关为 `192.168.55.1`，租约范围为 `192.168.55.20` 至 `192.168.55.199`（含两端）。默认下发 `1.1.1.1`，也可填写一个 IPv4 DNS 地址。

v1 网关随桌面会话默认关闭。它使用 pf NAT 和 IPv4 forwarding，支持范围限于专用以太网和显式配置的 VLAN，排除自动创建 `bridge0`、Internet Sharing 和 Wi-Fi 热点。更换入口、DNS 或出口前先按「关闭网关」。关闭、退出或会话中断时，helper 回收本次会话的网络改动。

### 网关 v2 与 userspace Tailscale

安装步骤同上。选择「已有雷电网桥」会启用 v2，专用网卡和 VLAN 也可勾选 v2。雷电直连默认使用 `192.168.2.0/24`、网关 `.1`、地址池 `.50–.150` 和 12 小时租期。只选择已有的 Thunderbolt Bridge。迁移前确认链路上只有一个 DHCP 服务，系统 pf 主规则保留 Apple 的 NAT、rdr 和过滤锚点。

1. 在「个人网关」选「系统出口」。如有独立的 userspace Tailscale 服务，填写其本机 SOCKS5 端口。也可以在 Clash 配置中使用已登录的内置 Tailscale 节点，把 `100.64.0.0/10` 的前置规则指向它，尾网和公网端口均填实际 Clash 混合端口（默认 `7890`）。内网 IPv4 由系统路由与 NAT 转发。
2. 如需 Clash DNS，在 DNS 设置中启用 `127.0.0.1:1053` 监听。使用内置节点时，将 `+.ts.net` 加入 Fake-IP 排除列表，域名策略填 `+.ts.net=ts://TAILNET-Node`，节点名称替换为自己的。网关「本机 DNS」填 `1053`，「DHCP 搜索域」填真实尾网域。使用 Fake-IP 时公网 SOCKS5 也需使用同一内核。留空本机 DNS 时下发「客户端 DNS」中的外部地址。
3. 启用前按需勾选常驻。助手可在桌面结束后继续运行，并在开机时检查入口硬件和本机服务后恢复。常驻分流依赖独立运行的 SOCKS5 和 DNS 服务。完全退出桌面会停止随桌面运行的内核。再次打开「个人网关」可停止常驻。
4. 在「发布本机出口、子网与 Serve」管理本机 Tailscale CLI 已连接的节点。可同时发布 Exit Node 和 `10.2.0.0/16`，也可把本机 HTTP 服务发布到节点或已定义的 `svc:msg`。实际可用性取决于尾网审批、访问策略、节点操作权限及本地服务状态。远端的 Exit Node 流量由 tailscaled 自身转发。网关分流只处理所选 LAN 入口。

[网关 v2 配置与验证](docs/spec/P09-gateway.md#网关-v2)

管理员可运行 `sudo make gateway-uninstall` 移除助手。安装位置为 `/Library/Application Support/Luzeflow Gateway`，系统 launchd 标签为 `dev.luzeflow.gateway`，桌面通过 `/var/run/dev.luzeflow.gateway.sock` 连接。升级和卸载均先调用原 helper 恢复网络。恢复失败时，安装器会保留 helper、客户端绑定和 `gateway.json`，处理报错后可重试同一命令。

## 开发与验证

```sh
make verge-web        # 新桌面的 TypeScript 检查与生产前端构建
make verge-test       # 新桌面前端测试
make verge-rust-test  # 新桌面 Rust 单测，使用 Tauri 测试上下文
make ci               # 代码检查与回归测试
make docs             # 产品与工程规格清单
```

`make ci` 覆盖新桌面、根 Rust 工作区、旧桌面前端、网关打包校验和原系统代理回归。原生 TUN 原型由 `make network-tun-test` 单独验证，当前 `Tunnel.m` 缺少会话生命周期实现，原型仍待完成。

`apps/desktop` 保留原工作台实现。原本地控制面、网关助手和 Tailscale 适配器在 `crates/`。`third_party/` 用于只读参考与官方二进制缓存，产品 fork 通过 Git subtree 维护。后续更新流程见[参考实现](docs/references.md)。

[产品需求](docs/prd/README.md) · [工程规格](docs/spec/README.md) · [执行与验证计划](docs/plan.md) · [隐私说明](PRIVACY.md) · [GPL-3.0-only](LICENSE)
