# P8 Rewrite — Spec

对应 PRD：[prd/P08-rewrite.md](../prd/P08-rewrite.md)

## 规则形状

```yaml
- id: ua-example
  url: "^https://example\\.com/"
  header:
    name: Host
    value: "^example\\.com$"
  action:
    type: set-header        # set-header | replace-url | replace-body
    name: User-Agent
    value: Luzeflow
    from: ""
    to: ""
```

`url` 与 `header` 至少提供一个；都提供时必须同时命中。无 matcher 的规则是错误，不得当直通。

## 纯函数

`apply_rewrites(request, rules, max_body_bytes=2_097_152)`

已实现于 `luzeflow-core`，v1 必须保持：

- 未命中：URL/headers/body 不变，`matched=false`
- `set-header` 大小写不敏感更新已有头，否则追加
- `replace-url` / `replace-body` 做字面替换，不是正则替换
- body 长度 `> 2MB`：不改 body，`body_passthrough=true`；仍可改 URL/Header
- 非 UTF-8 body：body 直通

检视代理必须调用该函数，禁止另写一套匹配。规则只存在 overlay。

## 验证

| 阶段 | 步骤 | 期望 |
| --- | --- | --- |
| 现在 | rewrite 单测 | URL/Header 命中、未命中直通、>2MB 不改 body、≤2MB 可改 |
| 功能 | 规则在 overlay | 订阅文件无 rewrite |
| 功能 | 检视代理接入 | 与纯函数结果一致 |
