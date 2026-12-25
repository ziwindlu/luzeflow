# Luzeflow 执行与验证计划

## 当前桌面主线

`apps/verge` 基于 Clash Verge Rev 构建。系统路由表见 [P21](spec/P21-system-routes.md)，Tailscale 见 [P16](spec/P16-tailscale-exit.md)，多级代理见 [P22](spec/P22-proxy-chains.md)。自定义规则沿用上游的订阅附加规则文件，个人网关沿用 P09、P19 和 P20 的助手与协议。`make preview-app` 打包该 fork。

`make verge-web`、`make verge-test` 和 `make verge-rust-test` 验证新桌面。网关的双网卡、VLAN、出口与回收验收继续使用下方真实设备矩阵。以下里程碑记录原工作台的需求和依赖。

## 桌面规则改版（P17）

以 P2、P3、P4 和工作台 API 为前置。先确定规则来源、匹配顺序和保存接口，然后并行交付 daemon 配置生成与保存、桌面编辑器与订阅读取。合并后核对 API 与页面状态，执行 `make docs` 和 `make ci`，再用 `make preview-app` 打包并验证本机规则热更新。验收见 [P17 规格](spec/P17-routing-rules.md)。

## DNS 配置（P18）

依赖 P2、P4 和工作台 API，可与系统代理、TUN、网关并行开发。

1. 定义 DNS 来源、覆写字段和工作台接口。
2. 并行实现 daemon 的合并与校验，以及桌面 DNS 表单。各自覆盖正常和失败路径。
3. 审查接口和覆写优先级，验证保存、恢复与订阅刷新，运行 `make docs` 和 `make ci`。
4. 运行 `make preview-app`，使用本机 DNS 和 HTTP 测试流量验证官方内核热更新。具体验收见 [P18 规格](spec/P18-dns.md)。

## 总序

| 切片 | 需求 | 主题 |
| --- | --- | --- |
| 0 | 文档/骨架 + P14 持续 | 本仓库当前阶段 |
| 1 | P10 + P1 | daemon OpenAPI health/version/config，首次启动可 health |
| 2 | P2 + P4 | 订阅导入 + overlay merge（core 已有 merge 测试） |
| 3 | P3 | 节点与模式写入 overlay |
| 4 | P5 + P13 的系统代理回收 | 系统代理开关及恢复 |
| 5 | P6 + P13 的 TUN 回收 | 增强模式开关及恢复 |
| 6 | P7 + P8 | 检视 CA/允许列表 + 已有 rewrite 纯函数接入 |
| 7 | P09 → P19 → P20 | 专用 LAN 网关、VLAN、Tailscale 转发出口 |
| 8 | P11 → P12 | CLI，然后 MCP |
| 9 | P1 GUI | 窗口接到真实 API |
| 10 | P13 | 退出/崩溃回收 |
| 11 | P14 | 发布前隐私/许可对照（平时持续） |

## 切片 0 — 骨架（进行中 / 本轮完成文档拆分）

**做**：文档、Makefile、CI、Cargo/Tauri 空壳、overlay/rewrite 纯函数、OpenAPI 骨架、一对一 PRD/spec。

**不做**：订阅运行时、系统代理、TUN、检视解密、DHCP、MCP 运行时。

**验证**：

```bash
make docs
make ci
# 可选：make refs   # 三个参考仓；无网络时跳过，不影响 ci
```

**通过标准**：无参考仓时 `make test` / `make lint` / `make ci` 仍通过；每个 P1–P14 都有 PRD 和 spec。

## 切片 1 — P10 + P1 控制面

**做**：`luzeflowd` 在 `127.0.0.1:9780` 提供 health/version/config；无订阅也可启动；9780 占用失败可见。

**验证**：

- 自动化：daemon 单测（绑定 loopback、非法 PUT 400 不落盘）
- `make ci`
- 手工：`curl http://127.0.0.1:9780/health` → `{"status":"ok"}`；`GET /version.kernel` 以 `Clash Meta` 开头

**出口**：控制面可当唯一后端；GUI 仍可空壳。

## 切片 2 — P2 + P4 订阅与 overlay

**做**：本地文件导入到 `subscriptions/current.yaml`；merge 保持现有纯函数语义；私有键剥离后再给 sidecar（本切片可先不拉起 sidecar，但剥离要有单测）。

**验证**：

- `cargo test -p luzeflow-core`（已有：不改写订阅、覆盖、默认端口）
- 新增：剥离私有键单测（若尚未覆盖）
- 手工：导入后改 overlay，订阅文件内容不变；再导入，overlay 仍在

## 切片 3 — P3 节点与模式

**做**：从 merge 结果列节点；`mode` / `selected-proxy` 只写 overlay；daemon 映射到内核 runtime，GUI 仍不打 9090。

**验证**：

- overlay PUT 后 GET 一致
- 订阅文件哈希不变
- `make ci`

## 切片 4 和 5 — 系统代理与增强模式

按 [P05](spec/P05-system-proxy.md)、[P06](spec/P06-tun.md) 和 [P13](spec/P13-shutdown.md) 验收。当前文档阶段只确认契约和顺序。

| 顺序 | 工作 | 通过标准 |
| --- | --- | --- |
| 1 | 冻结共用契约 | 确定 macOS 授权和 helper 部署、会话身份、白名单、回收协议，以及 `/workbench` 中两项功能各自的操作和状态。桌面根据应用结果显示状态，「规则／全局／直连」仍决定出站策略。 |
| 2 | 接入 P05 系统代理 | 本机 mixed 监听就绪后才能应用。覆盖权限拒绝、应用失败、用户修改过代理、正常关闭、内核停止和异常退出恢复。 |
| 3 | 接入 P06 增强模式 | 先用官方发行包验证普通用户内核可通过已授权的 TUN 资源收发流量，再接入 UI。确认设备和路由回读、失败撤销、Tailscale 冲突处理及退出回收。 |
| 4 | 验证组合行为并打包 | 两个开关独立，依次打开和关闭后网络可恢复，原订阅不变。通过 `make docs`、`make ci` 后用 `make preview-app` 打包，在获得管理员授权的测试 Mac 上做原生联调。 |

步骤 1 完成后，P05 的系统代理适配、P06 的 TUN 可行性验证、概览 UI 和测试替身可分独立写集并行。共用的 helper 分发、工作台 API 与进程退出编排由主线统一整合。先验收 P05，再合入 P06 原生接入。CI 使用替身与本机测试流量。真实系统代理和路由改动由手工验收发起。

## 切片 6 — P7 + P8 检视与 rewrite

**做**：CA 生成、允许列表、9782、接入 `apply_rewrites`；系统代理检视路径先做完。TUN+检视能做则做，不能则 GUI 明示降级。

**验证**：

- rewrite 纯函数保持绿
- 手工：默认关 = 原证书；空列表 = 不解密；列表内解密后仍进 mixed
- 无钉死绕过、无 JS hook

## 切片 7 — P09 → P19 → P20 网关

| 顺序 | 交付 | 验收关卡 |
| --- | --- | --- |
| 1 | [P09 专用 LAN 网关](spec/P09-gateway.md) | 先接好 P10 桌面鉴权和 P13 会话回收，再验证固定 DHCP 配置、系统 IPv4 出口固定、启停与失败回滚。 |
| 2 | [P19 VLAN](spec/P19-gateway-vlan.md) | P09 验收后，核对父口及标签、虚拟接口创建和回收。验证 DHCP 仅出现在所选 VLAN。 |
| 3 | [P20 Tailscale 转发出口](spec/P20-gateway-tailscale.md) | 使用 [P16](spec/P16-tailscale-exit.md) 的当前出口状态做只读预检，再分别验证 P09 专用网口与 P19 VLAN 上的下游转发。 |

Alpha 的管理员安装仅适用于本机预览包。在测试 Mac 的项目根目录先运行 `make preview-app`，再运行 `sudo make gateway-install`。helper 按 UID 及 daemon、桌面程序的 CDHash 验证连接。重新构建 App 后须再次运行安装命令。验收结束后用 `sudo make gateway-uninstall` 卸载。见 [P09 安装与会话](spec/P09-gateway.md#alpha-安装与会话)。CI 使用临时目录、报文、接口样例和会话替身。

### 网关验证矩阵

[网关 v2](spec/P09-gateway.md#网关-v2) 补充已有雷电网桥、userspace 分流、常驻和服务发布的独立验收。真实设备验收待执行。

| 层级 | 输入与步骤 | 通过标准 |
| --- | --- | --- |
| 自动化 P09 | 在内存传入 DHCP 发现、请求和续租报文，向临时 Unix socket 发送启停协议 | 核对地址分配、DNS 选项、冲突拒绝及会话关闭应答。 |
| 自动化 P19 | 参数校验和 macOS 接口清单样例包含物理口、桥成员、已有 VLAN、重复标签及重叠子网 | 核对候选资格、`1` 至 `4094` 的标签约束和拒绝路径。 |
| 自动化 P20 | Tailscale 状态样例、`tailscaleIp` 与出口组合、生成的 pf 规则 | 检查在线出口和本机地址条件，核对指定出口上的 NAT 与阻断规则。 |
| 桌面 API 验收 | `GET /gateway` 与 `PUT /gateway` 分别测试鉴权、参数、运行中改配置和 helper 故障 | 成功返回含 `recoveryRequired` 的 `GatewayStatus`。无有效令牌为 401，接口名语法非法为 400。名称合法但 helper 发现专用口不可用为 502。运行中改启用配置为 409，偏好读写失败为 500，所需 helper 不可用为 503。 |
| 手工 P09 | 在仅有 `169.254.0.0/16` 地址的专用以太网口直连设备。记录原地址，先测默认 DNS，再停用、修改 DNS、启用并续租 | 原有链路本地地址在启停后保留。客户端取得 `.20` 至 `.199` 内的租约、`/24` 掩码、网关 `.1` 和对应 DNS，通过系统选出的出口访问公网。 |
| 手工 P19 | 配置交换机的标记父口和下游端口。分别检查选中 VLAN、未标记网络和另一 VLAN | 只有选中 VLAN 的客户端从 Luzeflow 获得租约并能转发。停止后会话创建的 VLAN 消失，父口及已有 VLAN 保留。 |
| 手工 P20 | 记录 P16 已选在线节点的已知公网 IPv4。在专用以太网和 VLAN 各用真实客户端测租约、DNS、IPv4 连通性和公网出口。分别更换同一隧道上的出口节点、让路由改走其他接口 | 两种入口的客户端均从预期节点上网。daemon 识别节点替换后停用网关。改走其他接口的网关流量被 pf 丢弃。 |
| 手工回收 | 记录启用前状态，分别停用、退出桌面、终止会话，并测试管理员卸载。遇到 `recoveryRequired=true` 时，即使 `enabled=false` 也重新 `PUT /gateway` 提交 `enabled: false` | 回读两个字段均为 `false`，再对比接口和地址、DHCP、pf、IPv4 forwarding 及 launchd，核对会话资源已清理、既有资源已保留。 |

以上均为验收条件。P09、P19、P20 的真实网络和卸载验收均待执行。记录测试 Mac、入口和出口接口、下游设备、租约、DNS、实测公网 IPv4 及回收结果。本机只读预检与 API 状态回读单独记录。

## 切片 8 — P11 CLI → P12 MCP

**做**：先 CLI 客户端，再 MCP 工具映射同一 OpenAPI。

**验证**：

- daemon 关闭时 CLI 非 0
- CLI PUT 后 GUI/MCP GET 一致
- MCP 响应无 CA 私钥；工具描述写明空允许列表不解密
- `make ci`

## 切片 9 — GUI 接到 API（P1 IA）

**做**：Tauri 窗口按 PRD 信息架构展示真实控制面状态；空状态与错误可见。

**验证**：

- 文案：Luzeflow、Clash Meta、授权 HTTPS 检视；无 mihomo
- 开关与 CLI 读写同一 overlay
- 不复制 Verge 源码

## 切片 10 — P13 退出与崩溃

**做**：按 spec 关闭顺序回收；启动探测残留。

**验证**：

- 正常退出：系统代理恢复，网关停
- kill daemon 后再次启动：可清理，不哑巴残留
- `make ci`

## 切片 11 — P14 发布对照

**做**：对照 `PRIVACY.md`、`LICENSE`、关于页、sidecar 许可与文案。不在最后才第一次检查——切片 0–10 每次 `make ci` 都不得引入遥测或 mihomo 文案。

**验证**：发布清单全勾；`release.yml` 仍可先占位，接 notarize 另开。

## 本阶段禁令

- 不要为了「先做完计划」而实现切片 1–10
- 不要 copy-paste Clash Verge Rev
- 不要编译 in-tree Clash Meta
- 用户可见名称禁止 mihomo


## 依赖与并行（审查用）

关键路径（必须串行的主干）：

```
P14 持续约束
    │
P10 控制面 ─────────────┬──► P1 health/空状态
    │                   ├──► P11 CLI ──► P12 MCP
    │                   └──► 切片9 GUI 接真实 API
P4 overlay merge
    ├──► P2 订阅原文只读导入
    └──► P3 节点/模式
P8 rewrite 纯函数 ──► P7 检视接入
P5 系统代理 helper ──► P7 系统代理检视路径
P6 TUN ──► P7 TUN+检视（加严，可降级）
P10 鉴权 + P13 网关回收 ──► P09 专用 LAN ──► P19 VLAN ──► P20 Tailscale 转发出口
P16 当前 Tailscale 出口状态 ────────────────────────────► P20
P5 + P13 系统代理回收 ──► 独立验收 P5
P6 + P13 TUN 回收 ──► 独立验收 P6
P5+P6+P7+P09+P19+P20 ──► P13 完整退出/崩溃联调
```

先做（阻塞项）：

1. P10 控制面（loopback OpenAPI）——所有客户端的前置
2. P4 剩余：交给内核前剥离私有键（merge 已有）
3. P1 daemon health + 空状态文案
4. P2 订阅导入（依赖 P4）
5. P3 节点/模式（依赖 P2）
6. P5 系统代理（依赖 helper 白名单、P10、P13 系统代理回收）
7. P6 TUN（依赖官方 sidecar 验证、P13 TUN 回收）
8. P7+P8 检视接入（P8 纯函数已有；P7 依赖 P5 路径）
9. P09 网关 helper 和生命周期，再验收 P19 VLAN，最后验收 P20 Tailscale 转发出口
10. P11 再 P12
11. GUI 接 API
12. P13 跨功能退出联调

可以并行（写集不重叠时）：

| 波次 | 并行轨道 | 条件 |
| --- | --- | --- |
| 现在 Wave 1 | A `luzeflow-core` 剥离私有键 | 不改其他 crate |
| 现在 Wave 1 | B `luzeflowd` in-process OpenAPI（无 sidecar） | 不改 core/GUI |
| 现在 Wave 1 | C 桌面 IA 空状态与文案 | 只改 `apps/desktop/src` |
| Wave 2 | P2 导入落盘 vs P11 CLI 客户端 | daemon 契约已冻；CLI 只读 OpenAPI |
| Wave 3 | P5 系统代理适配、P6 TUN 验证、概览 UI 与测试替身 | 先冻结 helper 与控制面契约。网关按切片 7 集成。 |
| 不可并行 | P7 与未完成的 P5 | 检视要接管系统代理目标端口 |
| 不可并行 | P12 与未完成的 P10/P11 | MCP 只是又一个 HTTP 客户端 |
| 不可并行 | P13 跨功能联调与未完成的 P5/P6/P7/P09/P19/P20 | 各功能随自己的切片交付回收动作，全部具备后合测。 |
| 全程并行 | P14 文案/许可证检查 | 每个切片的审查项，不是独立功能开关 |

系统代理和 TUN 当前处于规格阶段。对应功能阶段开启后再认领实现写集。
