# P14 隐私与许可 — Spec

对应 PRD：[prd/P14-privacy-license.md](../prd/P14-privacy-license.md)

## 数据与隐私

- 无账号、无遥测、无云同步
- CA 私钥只在本机数据目录
- 控制面 loopback
- `PRIVACY.md` 必须与真实行为一致

## 许可与供应链

- 整包 GPL-3.0-only
- 桌面 fork 保留 Clash Verge Rev 的提交来源、作者与 GPL 许可证，`third_party/` 仅存只读参考
- 不把 `third_party/` 参考源码打进安装包
- sidecar 资源文件名可以是 `mihomo-darwin-*-<tag>.gz`；用户可见名称仍是 Clash Meta

## 发布（非本骨架）

`.github/workflows/release.yml` 仍是 `workflow_dispatch` 占位。v1 才接 universal/分别构建、嵌入官方 sidecar、notarize。

## 验证

| 阶段 | 步骤 | 期望 |
| --- | --- | --- |
| 现在 | `LICENSE`、`PRIVACY.md`、文案扫描 | GPL-3.0-only；用户文档无 mihomo |
| 每个切片 | 不引入遥测 / 第二后端 | 持续 |
| 发布前 | 关于页 | 许可证 + Clash Meta 版本 |
