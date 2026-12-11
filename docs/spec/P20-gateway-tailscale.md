# P20 网关使用 Tailscale 出口 — Spec

对应 [P20 需求](../prd/P20-gateway-tailscale.md)。

## 出口确认

- Tauri 在启用前刷新 [P16](P16-tailscale-exit.md) 的 `status --json`，检查客户端已连接、当前出口在线，并取 Mac 自己在 `100.64.0.0/10` 内的 IPv4。原生桥将该地址作为 `tailscaleIp` 提交给已认证的 `PUT /gateway`。出口节点的选择和清除由 P16 管理。
- `enabled=true` 且 `egress=tailscale` 时，直接调用 API 也需传入 `tailscaleIp`。缺失或超出范围返回 400。其他请求可省略或传 `null`。该地址供 helper 启用和运行中核对，状态响应和 overlay 均省略它。字段定义见 [P09 控制面](P09-gateway.md#控制面)。
- helper 查询 `1.1.1.1`、`8.8.8.8` 和所配 DNS 的 IPv4 路由，要求三者使用同一 `utunN`，且该接口持有所传的本机地址。路由或地址归属不符，启用返回 502。配置 LAN 地址后还须能经入口到达 `192.168.55.2`。
- daemon 记录启用时的 Tailscale 出口节点身份，运行中定期读取当前出口并核对。即使本机 IPv4 和 `utunN` 仍相同，只要出口节点被替换，也要停用网关并回收会话。使用替换后的节点需重新显式启用。
- helper 复查接口、地址归属、路由、pf 与 forwarding，检查失败时结束会话。pf 只在已确认的隧道上为带网关标记的流量做 NAT。系统将流量路由至另一接口时，pf 直接丢弃。停用或重试回收可提交 `enabled=false`，无需在线出口。

## 预检与实际客户端验收

只读预检可在 Mac 上核对 Tailscale 当前出口、本机 IPv4 和上述路由对应的接口。`GET /gateway` 用于读取会话状态和已启用的实际接口。启用前 `activeInterface` 和 `egressInterface` 均为 `null`。

自动化可用 Tailscale 状态样例、参数校验、pf 规则文本及 Unix socket 替身检查本机逻辑。手工验收分别从 P09 以太网和 [P19 VLAN](P19-gateway-vlan.md) 的真实客户端测租约、DNS、IPv4 连通性及可区分的公网出口。再分别更换同一隧道上的出口节点、断开隧道，核对网关停止和下游转发中止。两种入口的真机结果均待记录。见[验证矩阵](../plan.md#网关验证矩阵)。
