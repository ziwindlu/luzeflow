# 贡献指南

感谢你对 Luzeflow 的兴趣。当前桌面开发位于 `apps/verge` 的 Clash Verge Rev fork，网关和 Tailscale 后端在 `crates/`。请先读 [README](README.md)、[PRD 索引](docs/prd/README.md)、[Spec 索引](docs/spec/README.md)、[执行计划](docs/plan.md)、[设计文档](docs/design.md) 和 [AGENTS.md](AGENTS.md)。

## 开发环境

- Rust stable（含 `rustfmt`、`clippy`）
- Node.js 与 pnpm
- 可选：`make refs` 所需的 git 网络访问

```bash
make setup
make ci
```

需要对照 Clash Meta、Clash Verge Rev 或 hudsucker 时：

```bash
make refs
```

参考仓位于 `third_party/`，只读，不进 git。

## 提交范围

欢迎：

- 文档勘误与设计澄清
- 工具链、CI、OpenAPI 骨架
- overlay / rewrite 纯函数及其测试
- 桌面工作台及其测试，包括订阅、规则、出站、日志与 Tailscale

暂不接受：

- 系统代理、TUN、检视解密、CLI/MCP 运行时的提前实现
- 缺少来源和许可证的上游代码片段
- 内核 in-tree fork
- 用户可见文案中的 mihomo 字样

## 代码约定

- Rust：`cargo fmt`，`clippy -- -D warnings`
- 前端：Biome
- OpenAPI：`redocly lint docs/openapi/luzeflow.yaml`
- 不要添加 `just` 或 `cargo-make`
- 不要提交 `third_party/`、sidecar 二进制或 `node_modules/`

## 许可证

贡献将按 GPL-3.0-only 授权。提交即表示你有权按该许可证提供代码。
