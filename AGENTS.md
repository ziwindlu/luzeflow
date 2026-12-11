# Agent 约定

桌面主线是 `apps/verge` 下的 Clash Verge Rev fork。系统路由表、Tailscale、多级代理、自定义规则和个人网关均在此实现。`apps/desktop` 是原工作台，保留用于回归和迁移。产品范围见 `docs/prd/`，实现约束见 `docs/spec/`，执行顺序见 `docs/plan.md`。

## 必须遵守

- 本地入口只有根目录 `Makefile`。不要引入 `just`、`cargo-make` 或其他任务运行器。
- `third_party/` 只读，且必须保持 gitignore。用 `make refs` / `make refs-update` 维护，不要把参考仓推进 git。
- 在 `apps/verge` 的上游 Git 基线上开发，保留提交来源、作者及 GPL 许可证。用 Git subtree 合入后续上游变更。
- 内核只使用官方 Clash Meta 发行包 sidecar（`make sidecar`）。不要编译 in-tree fork，也不要把 `third_party/clash-meta` 接进构建。
- 对外文案写「Clash Meta 内核」和「授权 HTTPS 检视」。用户可见名称、窗口标题、README、OpenAPI `info` 禁止出现 mihomo。
- 控制面默认 `127.0.0.1:9780`。默认端口：mixed `7890`，内核 API `9090`，检视 `9782`。
- 授权 HTTPS 检视默认关闭，主机允许列表默认为空。不要设计钉死绕过或 JS hook。
- 网关 v1 只允许指定网卡 DHCP `192.168.55.0/24` + pf NAT + forwarding。不要自动创建 `bridge0`，不要用 Internet Sharing，不要做 Wi-Fi 热点。
- 改 Rust 后保持 `cargo fmt` 与 `clippy -D warnings`。改前端后走 Biome。改 OpenAPI 后走 `redocly lint`。
- 为工作台业务逻辑和失败路径补单测。测试使用临时数据目录和本机测试流量，保持测试机的系统网络设置。

## 建议工作流

1. `make setup`
2. 需要对照上游时再 `make refs`
3. `make lint` 与 `make test`，或直接 `make ci`
4. 提交前确认 `third_party/` 仍未被跟踪
