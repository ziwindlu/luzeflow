# P11 CLI — Spec

对应 PRD：[prd/P11-cli.md](../prd/P11-cli.md)

包：`crates/luzeflow-cli`。二进制名称 `luzeflow`。

## 子命令

```
luzeflow health
luzeflow version
luzeflow config get
luzeflow config put --file overlay.yaml
luzeflow inspect get
luzeflow inspect set --enabled true|false --host example.com
luzeflow gateway get
luzeflow gateway set --enabled true|false --interface en9
```

全局默认 `--base-url http://127.0.0.1:9780`。只当 HTTP 客户端。

退出码：控制面不可达 ≠ 0；400/409 映射非 0；成功 0。

二进制可后置于控制面可用之后实现，crate 已存在。

## 验证

| 阶段 | 步骤 | 期望 |
| --- | --- | --- |
| 现在 | crate 占位编译 | `cargo test --workspace` 绿 |
| 功能 | daemon 未启动 | `luzeflow health` 非 0 |
| 功能 | config put 后 GUI GET | 一致 |
