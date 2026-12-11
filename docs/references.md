# 参考实现

本地参考仓只读，不进 git。不要把 Clash Verge Rev 源码粘贴进本仓库。内核运行时用官方 Clash Meta 发行包，不编译这些参考树。

## 维护桌面 fork

`apps/verge` 是带 Git 祖先关系的 subtree，保留上游 GPL-3.0 许可证、作者与历史。初始基线为 `82d76113f28ebccaa29b98379c49e2bfedebf45a`。新克隆可将 `clash-verge-rev/clash-verge-rev` 添加为 `upstream`。要升级时先选定并审阅上游提交，再在工作分支执行 `git fetch upstream dev` 和 `git subtree merge --prefix=apps/verge <已审阅的提交>`，验证 `make ci` 与 `make preview-app`。

## 克隆只读参考

```bash
make refs
make refs-update
```

等价命令：

```bash
git clone --depth 1 --branch Meta https://github.com/MetaCubeX/mihomo.git third_party/clash-meta
git clone --depth 1 --branch dev https://github.com/clash-verge-rev/clash-verge-rev.git third_party/clash-verge-rev
git clone --depth 1 https://github.com/omjadas/hudsucker.git third_party/hudsucker
```

Sidecar（同样 gitignore）：

```bash
make sidecar
```

从官方 Releases 解析 latest tag，再拉取 `mihomo-darwin-arm64-<tag>.gz` 与 `mihomo-darwin-amd64-<tag>.gz`，解压到 `third_party/sidecars/`。

## 目录与用途

| 路径 | 上游 | 分支 | 许可（上游） | 本仓库用途 |
| --- | --- | --- | --- | --- |
| `third_party/clash-meta` | [MetaCubeX/mihomo](https://github.com/MetaCubeX/mihomo) | `Meta` | 上游仓库声明为准（Clash Meta 内核实现） | 只读对照配置字段、API、TUN 行为；**不**编进 Luzeflow |
| `third_party/clash-verge-rev` | [clash-verge-rev/clash-verge-rev](https://github.com/clash-verge-rev/clash-verge-rev) | `dev` | GPL-3.0 | 只读对照桌面交互与信息架构；**禁止 copy-paste 源码** |
| `third_party/hudsucker` | [omjadas/hudsucker](https://github.com/omjadas/hudsucker) | 默认分支 | MIT | 只读对照授权 HTTPS 检视的 MITM 中间件用法 |
| `third_party/sidecars/` | 官方 Clash Meta 发行包 | 最新 Release | 随上游二进制 | 运行时 sidecar，不提交 |

[DNS 配置](spec/P18-dns.md)参考 Clash Verge Rev 的 `src/components/setting/mods/dns-viewer.tsx`，采用独立 DNS 覆写、分组上游和域名策略表单。内核字段与校验条件见 Clash Meta 的 `docs/config.yaml` 和 `config/config.go`。

Surge 无源码可克隆。只参考 Knowledge Base：

- 总览：[Surge Knowledge Base](https://kb.nssurge.com/)
- Gateway：[Gateway](https://kb.nssurge.com/surge-knowledge-base/guidelines/gateway)
- Gateway 性能：[Gateway Performance Issue](https://kb.nssurge.com/surge-knowledge-base/guidelines/gateway-performance-issue)
- HTTP 协议：[HTTP Protocol Version](https://kb.nssurge.com/surge-knowledge-base/technotes/http-protocol-version)

公开 KB 当前没有独立的 MITM / Rewrite 手册页；实现时以本仓库 `docs/design.md` 的授权检视规则为准，并把 Surge 仅当作产品行为参考，而不是可复制的源码。

## 使用边界

- 参考仓可以读、可以在设计讨论里引用路径，不能变成 Luzeflow 的 git submodule。
- `third_party/clash-verge-rev` 可用于比对上游；产品修改在 `apps/verge` 中提交。
- 对外沟通只说 Clash Meta。仓库内部为匹配上游资源名可以出现 `mihomo-darwin-arm64-<tag>.gz` 这类文件名。
