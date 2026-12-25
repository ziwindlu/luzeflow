# P09 专用 LAN DHCP 网关 — Spec

对应 [P09 需求](../prd/P09-gateway.md)。机器契约见 [OpenAPI](../openapi/luzeflow.yaml)。

以下默认配置和会话协议适用于 v1。显式提供 `lan` 的扩展见[网关 v2](#网关-v2)。

## Alpha 安装与会话

Alpha 管理员安装仅适用于本机预览包。在测试 Mac 的项目根目录先执行 `make preview-app`，再由管理员执行 `sudo make gateway-install`。安装时登记授权 UID、daemon 与桌面程序的代码签名哈希（CDHash）。重新构建 App 后哈希会改变，须再次执行 `sudo make gateway-install`。普通用户在预览包中启停网关。卸载时在项目根目录执行 `sudo make gateway-uninstall`。

- launchd 以 root 运行 helper。daemon 通过 `/var/run/dev.luzeflow.gateway.sock` 连接，核对服务端 UID 为 root。helper 的 socket 权限为 `0600`。它核对对端 UID、daemon 进程的 CDHash 和其桌面父进程的 CDHash，均须与安装时的登记值匹配。
- daemon 枚举接口、提供桌面状态。helper 处理 `status`、`enable_gateway` 和 `disable_gateway`，每次服务一个活动网关。启用后 daemon 持有连接，关闭连接的写端请求停用，helper 回收后返回结果。会话断开也触发回收。详见 [P13](P13-shutdown.md)。
- overlay 保存 `interface-name`、`subnet`、`vlan-id`、`egress`、`dns-server`，写入的 `enable` 始终为 `false`。读取旧的 `gateway.enable: true` 也不会自动启用。

## IPv4 数据路径

- `vlanId=null` 时选 `dedicated=true` 的已有接口。无 IPv4 或仅有 `169.254.0.0/16` 链路本地地址的以太网口均可作为候选。helper 在原地址之外添加网关地址，回收时保留原有链路本地地址。指定标签时按 [P19](P19-gateway-vlan.md) 创建 VLAN。helper 检查接口可用性和本机子网重叠，将 DHCP 的 UDP 67 绑定到实际 LAN 接口。用户须先确认广播域已隔离。
- LAN 地址为 `192.168.55.1/24`。DHCP 地址池为 `192.168.55.20` 至 `192.168.55.199`，租期一小时，下发掩码 `255.255.255.0`、路由器 `192.168.55.1` 和一个 IPv4 DNS，默认 `1.1.1.1`。
- `egress=internet` 按本机 IPv4 路由核对 `1.1.1.1`、`8.8.8.8` 和所配 DNS，要求三者的出口接口一致，且与入口分离。`egress=tailscale` 还须按 [P20](P20-gateway-tailscale.md) 确认出口节点和隧道。pf 标记选中 LAN 子网的转发流量，只允许从确认的接口出站并做 NAT。系统将流量路由到其他接口时，pf 丢弃该流量。
- helper 定期复查接口、IPv4 路由、pf 和转发状态。检查失败时结束网关会话并发起清理，重新启用须由用户发起。网关沿用系统选路。自动创建 `bridge0`、Internet Sharing 和 Wi-Fi 热点均在范围外。

## 应用与回收

- helper 检查 pf 锚点、出口和入口，写入恢复记录，按需创建 VLAN。先装入口阻断规则，再配置 LAN 地址并核对到 `192.168.55.2` 的路由。绑定 DHCP、装载网关 pf 规则并按需开启 IPv4 forwarding，健康检查通过后回报 `Running`。
- 启用中途失败、停用或会话中断均进入回收。helper 释放 DHCP socket，根据恢复记录处理转发开关、自建 VLAN 或已添加的地址、网关子网相关 pf 状态、专用锚点及 pf 启用引用。原先已打开的 forwarding 保留。真实回收效果见[验证矩阵](../plan.md#网关验证矩阵)。
- helper 重启及下一次启用前先处理遗留恢复记录。daemon 在启用后保存偏好，写入失败会请求停止。活动会话重复提交相同启用配置可返回当前状态，更改参数须先停用。
- 回收失败后读取 `GET /gateway`。若 `recoveryRequired=true`，即使 `enabled=false`，仍用当前配置重新 `PUT /gateway`，将 `enabled` 设为 `false` 并省略 `tailscaleIp`。回读 `enabled=false` 且 `recoveryRequired=false` 后确认本次停用完成。

## 控制面

桌面 daemon 在 `127.0.0.1:9780` 提供 `GET /gateway` 和 `PUT /gateway`。两者都校验 `desktopSession` Bearer 令牌。`GET` 读取状态，`PUT` 接收 `GatewaySettings`，成功均返回 200 和 `GatewayStatus`。缺 helper 时 `GET` 仍可返回已保存的偏好和 `helperReady: false`。

| `GatewaySettings` 字段 | 规则 |
| --- | --- |
| `enabled` | 必填布尔值。新桌面会话默认关闭。 |
| `interfaceName` | 必填字符串。直接启用时为 `enN` 或已有 `vlanN`，创建 VLAN 时为父口 `enN`。`N` 为数字，接口名最多 15 个字符。关闭且无 VLAN 标签时可为空。 |
| `subnet` | 必填，固定为 `192.168.55.0/24`。 |
| `vlanId` | 可省略或为 `null`，表示直接使用已有接口。创建 VLAN 的标签为整数 `1` 至 `4094`。 |
| `egress` | 可省略，默认 `internet`。也可选 `tailscale`。 |
| `dnsServer` | 可省略，默认 `1.1.1.1`。须为 IPv4 地址，排除 `0.0.0.0/8`、回环、链路本地、网关子网及首字节 ≥224 的地址。 |
| `tailscaleIp` | 启用 `tailscale` 出口时必填本机 `100.64.0.0/10` 内的 IPv4，由 Tauri 读取并补入。其他请求省略或传 `null`。 |

`GatewayStatus` 返回除 `tailscaleIp` 外的六个配置字段，并补齐默认值。`enabled` 取自当前网关会话。以下状态字段均始终返回。

| `GatewayStatus` 字段 | 含义 |
| --- | --- |
| `helperReady` | 布尔值。表示当前桌面会话能否与网关 helper 建立经认证的通信。 |
| `recoveryRequired` | 必填布尔值。`true` 表示网关资源待回收，即使 `enabled=false` 也需再次提交 `enabled: false` 的 `PUT /gateway`。 |
| `interfaces` | 接口列表，每项含字符串 `name`、`label` 以及布尔值 `dedicated`、`supportsVlan`。能力标志表示本机候选资格。接线与交换机隔离须由用户确认。没有可用数据时返回 `[]`。 |
| `activeInterface` | 已确认的实际 LAN 接口名。使用 VLAN 时为虚拟接口名。未生效时为 `null`。 |
| `egressInterface` | 已确认的上联接口名。无可用转发路径时为 `null`。 |
| `message` | 当前状态说明或需处理的错误。没有提示时为 `null`。 |

| HTTP 状态 | 行为 |
| --- | --- |
| `400` | `PUT` 请求体、接口名、VLAN 标签、DNS 或 Tailscale 地址非法。子网不符为 `subnet_unsupported`，缺少或不合法的接口名为 `interface_required`。 |
| `401` | `GET` 或 `PUT` 缺少有效的桌面会话令牌。 |
| `409` | `PUT` 在活动会话中提交了不同的启用配置。先提交 `enabled: false`，再启用新配置。 |
| `500` | `GET` 或 `PUT` 读取网关偏好失败，或 `PUT` 保存失败。 |
| `502` | `PUT` 到达 helper 后操作失败。例如接口名语法合法，但预检枚举发现专用口已消失、被占用或不再合格。网络预检、应用、回收或协议应答失败也可返回 502。 |
| `503` | `PUT` 所需的 root helper 未安装或连接不可用。 |

## 验证

`ControlPlane::bind` 的独立测试路由使用临时目录，可保存关闭时的配置，合法启用请求返回 503。实际桌面由 `bind_workbench` 挂载鉴权路由。DHCP 报文、接口样例、pf 规则生成及 Unix socket 替身分别验证本机逻辑。专用网口、真实客户端续租、出口连通性、退出回收与管理员卸载均待[手工验收](../plan.md#网关验证矩阵)。


## 网关 v2

`GET /gateway` 和 `PUT /gateway` 共用以下扩展。省略 `lan` 时执行 v1 校验。传入时网段支持规范的 RFC 1918 IPv4 /24，网关固定使用该段的 .1。入口可为 v1 已支持的以太网、VLAN，或系统硬件清单标为 Thunderbolt Bridge 的已有 `bridge0`。后者需要用户显式选择，复用其已有的同网段 .1/24 地址。其他接口上的重叠网段仍会阻止启用。回收日志记录实际网关和地址归属，历史记录兼容 v1。

| `lan` 字段 | 处理方式 |
| --- | --- |
| `poolStart`、`poolEnd`、`leaseHours` | 必填，地址池尾号 2–254，含两端。租期 1–24 小时。租约按网卡、MAC、VLAN 和网段区分。 |
| `searchDomain` | 可选，单个 ASCII 域名，最长 120 字节。DHCP 同时发送选项 15 和 119。 |
| `tailnetPort`、`publicPort` | 选填本机回环 SOCKS5 端口。按网桥入站目标将尾网 IPv4 与普通公网 IPv4 分别交给对应服务。内网、回环、链路本地、多播和广播地址排除在公网分流外。 |
| `dnsPort` | 选填本机回环 DNS 端口。此时 `dnsServer` 必须等于网关 .1。只有发往网关 53 的 DNS 查询进入该服务。Fake-IP、MagicDNS 及分域规则由对应解析服务管理。 |
| `alwaysOn` | 默认关闭。显式启用才写入管理员安装目录下的 `resident.json`。常驻及本机端口分流仅与 `egress=internet` 配合使用。 |

本机服务端口范围为 1024–65535。启用前确认 SOCKS5 免认证握手与 DNS TCP 监听。助手在专用 pf 锚点中加载 rdr 和 NAT，转发套接字绑定入口地址和接口，用 Darwin 的 DIOCNATLOOK 读取原始目标。TCP 使用 SOCKS5 CONNECT，UDP 要求代理支持 UDP ASSOCIATE。UDP 会话按来源和原始目标区分，空闲 60 秒释放。网关 DNS 接受 TCP/UDP，转发给配置的回环服务。分流仅作用于所选入口的 TCP/UDP。启动助手、发布 Tailscale 服务及在桌面启动内核是独立操作。

常驻请求使用单独的 `enable_resident` 协议。普通桌面会话仍以断开连接触发回收。launchd 启动后先处理旧恢复日志，再核对常驻记录的 UID、入口 MAC 和网络条件。启动失败时每 15 秒重试，在桌面可读到等待状态并取消。显式停用删除常驻意图并回收网络。导入备份只恢复偏好。系统出口发布与 Serve 设置由系统 Tailscale 持有，按 CLI 运行用户权限操作，提交前比对节点与配置，提交后回读。

### v2 验证

`make test-root` 覆盖雷电接口样例、租约、搜索域、pf 语法检查、常驻会话与 CLI 参数。`make test-managed-routing` 在临时目录启动官方内核，使用本机 TCP/UDP 回环和 DNS 验证转发。真机验收需要独立的雷电下游设备，验证续租、尾网节点、内网 NAT 和公网连接，再验证退出桌面、重启恢复、主动停用及保留原地址。另从已授权的远端验证出口、已接受的子网及 Serve。
