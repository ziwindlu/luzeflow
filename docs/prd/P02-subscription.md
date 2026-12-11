# P2 导入订阅且不改原文

对应规格：[spec/P02-subscription.md](../spec/P02-subscription.md)  
计划切片：[plan.md](../plan.md) 切片 2

## 故事

我导入一份 Clash YAML 订阅后，可以反复更新这份订阅，本机覆盖不被冲掉，订阅文件本身也不被 Luzeflow 改写。

## 验收

- 支持从本地文件导入；v1 至少支持一份当前订阅
- 导入后磁盘上的订阅副本与源文件内容一致（允许文档化的 YAML 规范化，但不得丢失 `proxies` 等业务字段）
- 之后修改 overlay（端口、选中节点、检视开关）不回写订阅文件
- 重新导入 / 刷新订阅后，overlay 仍在，运行时配置 = 新订阅 + overlay
- 非 YAML mapping 的文件导入失败，且不覆盖已有订阅

## 本需求不做

- 多订阅并行（v1 一份当前订阅即可）
- 远程订阅自动拉取调度（可后置；本需求只钉「原文不被改写」）
- 把 overlay、CA、rewrite 写进订阅

## 依赖

- P4 merge 语义
- 数据目录约定见 P14 / spec 总览

## 验证

当前骨架：`luzeflow-core` overlay 合并单测必须证明订阅字符串不被函数改写。功能阶段再测导入落盘。
