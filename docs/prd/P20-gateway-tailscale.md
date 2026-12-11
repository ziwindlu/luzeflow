# P20 网关使用 Tailscale 出口

对应 [P20 规格](../spec/P20-gateway-tailscale.md)。

## 故事

Mac 已通过 Tailscale 连接到一个在线出口节点。我希望连接到 Luzeflow 网关的设备可以选用这个出口，同时保留 Mac 原有的 Tailscale 设置。

## 验收

- 网关默认使用系统 IPv4 出口。用户可为专用以太网或 VLAN 上的网关流量显式选用当前已启用的 Tailscale 出口。Mac 的 Tailscale 出口选择、切换和清除归 [P16](P16-tailscale-exit.md)。
- 桌面启用前读取本机 Tailscale 状态，确认当前出口在线。helper 确认公网 IPv4 和客户端 DNS 均经持有本机 Tailscale IPv4 的隧道后，桌面显示实际出口接口。
- 运行中 daemon 定期核对启用时选定的出口节点。节点被替换时，即使隧道接口相同，也停止网关。helper 检测到隧道地址或出口路由不再匹配时也会停止转发。使用新出口须由用户重新启用。

## 依赖与验证

使用 [P09 网关](P09-gateway.md) 和可选的 [P19 VLAN](P19-gateway-vlan.md)。本机只读预检用于核对当前节点和隧道。两种入口的客户端租约、DNS、连通性及公网出口 IPv4 均待[手工验收](../plan.md#网关验证矩阵)。
