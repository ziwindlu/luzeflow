# P8 Rewrite

对应规格：[spec/P08-rewrite.md](../spec/P08-rewrite.md)  
计划切片：[plan.md](../plan.md) 切片 6

## 故事

我对命中的请求改 URL、Header 或小 body；没命中或 body 太大则直通。

## 验收

- 规则可按 URL 正则和/或 Header 正则匹配，二者至少要有一个
- 动作：设置 Header、替换 URL、替换 body
- 未命中：URL / Header / body 原样直通
- 命中但 body 长度大于 2MB：允许改 URL/Header，不改 body
- 非 UTF-8 body 不做 body 替换，视为直通
- rewrite 规则只存在 overlay，不写回订阅

## 本需求不做

- JS hook
- 响应流无限缓存
- v1 单独的 `/inspect/rewrites` 资源（规则走 `/config` overlay）
- `from`/`to` 做正则替换（v1 字面替换，除非后续 PRD 变更）

## 依赖

- P4 overlay 存储
- P7 检视代理必须调用同一套纯函数，禁止另写匹配器

## 验证

当前骨架：`luzeflow-core` rewrite 单测必须绿灯（URL/Header 命中、未命中直通、>2MB body 不改）。
