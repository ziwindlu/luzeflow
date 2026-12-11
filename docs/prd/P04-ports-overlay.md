# P4 默认端口与 overlay 覆盖

对应规格：[spec/P04-ports-overlay.md](../spec/P04-ports-overlay.md)  
计划切片：[plan.md](../plan.md) 切片 2

## 故事

我不用手写端口也能工作；若 overlay 指定了端口，则以 overlay 为准。

## 验收

- 缺省：mixed `7890`，内核 API `9090`，检视 `9782`，控制面 `9780`
- 订阅未声明上述端口时，只补进运行时配置，不改订阅文件
- overlay 声明 `mixed-port` / `external-controller` / `inspect-port` 时覆盖缺省
- overlay 的顶层键覆盖订阅同名键；序列（如 `proxies`）整段替换，不按索引缝合
- 控制面 `9780` 被占用时启动失败并可见报错，v1 不得悄悄换端口

## 本需求不做

- v1 不做 `control-port` 字段
- 不把默认端口写回订阅
- 不把 Luzeflow 私有键交给内核当 Clash 字段使用（剥离规则见 spec）

## 依赖

- 已有 `luzeflow-core` merge 纯函数，功能阶段必须保持其语义

## 验证

当前骨架：`cargo test -p luzeflow-core` 覆盖字段覆盖、序列替换、默认端口、非 mapping 拒绝。
