# P11 CLI

对应规格：[spec/P11-cli.md](../spec/P11-cli.md)  
计划切片：[plan.md](../plan.md) 切片 8

## 故事

我不打开窗口也能查状态、改 overlay、开关检视和网关。

## 验收

- CLI 只打控制面，不直连 sidecar
- 至少覆盖 health / version / config / inspect / gateway 的读写
- 默认连接 `127.0.0.1:9780`
- 二进制后置于控制面可用之后，但需求在 v1 内，不算 v1.x

## 本需求不做

- CLI 自己 merge 配置并写 sidecar 文件
- CLI 直接调 helper
- 把 CLI 做成第二个真相源

## 依赖

- P10 控制面已可服务
- crate `crates/luzeflow-cli` 已占位，二进制可后置

## 验证

功能阶段：控制面关闭时非 0 退出；GET/PUT 与 GUI 看到同一 overlay。当前骨架不要求 CLI 二进制可执行。
