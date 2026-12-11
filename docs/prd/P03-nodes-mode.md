# P3 节点与模式

对应规格：[spec/P03-nodes-mode.md](../spec/P03-nodes-mode.md)  
计划切片：[plan.md](../plan.md) 切片 3

## 故事

我能看到订阅里的代理节点，选择其中一个，并切换 `rule/global/direct` 一类 Clash 模式。

## 验收

- 节点列表来自订阅 `proxies`（以及 overlay 若整段替换了 `proxies`）
- 选中节点写入 overlay，不写回订阅
- 模式写入 overlay
- 切换后 sidecar 使用 merge 后的运行时配置
- 未选节点时允许停留在空选中，不得伪造一个默认节点写回订阅

## 本需求不做

- 延迟测试可后置，不阻塞选中
- 不在 GUI 直连 sidecar `9090` 改节点
- 不为选中节点去改订阅 `proxies` 顺序

## 依赖

- P2 已有当前订阅
- P4 overlay 覆盖 / 序列整段替换

## 验证

功能阶段：改选中节点后订阅文件哈希不变；`GET /config` 的 overlay 含新值；内核运行时配置已 merge。
