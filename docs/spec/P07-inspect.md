# P7 授权 HTTPS 检视 — Spec

对应 PRD：[prd/P07-inspect.md](../prd/P07-inspect.md)

## 实现选型

`hudsucker` + `rcgen`。默认不监听 9782。CA 在数据目录生成，私钥不进 API、不进 overlay、不进订阅。

## API

```json
{
  "enabled": false,
  "listenPort": 9782,
  "allowedHosts": []
}
```

- `enabled=true` 且 CA 未信任：409 `ca_not_trusted`
- `enabled=true` 且 `allowedHosts` 为空：允许设置，运行时不解密任何主机
- PUT 不得接受对 `*` 解密的隐藏开关
- rewrite 列表经 `/config` overlay 管理

`allowedHosts` v1 精确主机名，大小写不敏感，无通配符。

## 状态机

```
disabled ──enable──► enabling ──ca trusted && listen ok──► enabled
    ▲                   │
    │                   └──ca missing/untrusted/listen fail──► disabled + error
    └────────disable────────────────────────────────────────── enabled
```

解密判定：

```
if !inspect.enabled: passthrough_tls
else if host not in allowedHosts: passthrough_tls
else: intercept_and_maybe_rewrite
```

## 流量

系统代理 + 检视开：

```
App → 系统代理 127.0.0.1:9782 → 检视代理
        ├ host not allowed → CONNECT/透传到 mixed 7890（不解密）
        └ host allowed → 解密 → rewrite → 再连 mixed
```

v1 固定：检视后的请求仍进 Clash Meta mixed，不绕过节点规则。

TUN+检视主方案：系统代理走 9782；TUN 经 fake-ip/redir 送入同一检视代理。若被内核限制卡住，必须写明降级：**TUN 流量 v1 不检视，仅系统代理路径检视**，并在 GUI 明示。P7 默认验收以系统代理路径为准。

不做钉死绕过、不做 JS hook。

## 验证

| 阶段 | 步骤 | 期望 |
| --- | --- | --- |
| 现在 | 不实现检视代理 | `make ci` 绿 |
| 功能 | 默认关访问 HTTPS | 原站点证书 |
| 功能 | 开检视、空列表 | 仍不解密 |
| 功能 | 列表内主机 | 由 Luzeflow CA 签发；随后仍走 mixed |
