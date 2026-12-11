# P14 隐私与许可

对应规格：[spec/P14-privacy-license.md](../spec/P14-privacy-license.md)  
计划切片：[plan.md](../plan.md) 切片 0 起持续检查

## 故事

我知道软件本地运行、检视需授权，并且源码是 GPL。

## 验收

- 无遥测、无账号
- `PRIVACY.md` 与产品行为一致
- 许可证 GPL-3.0-only
- 桌面 fork 保留 Clash Verge Rev 的提交来源、作者与 GPL 许可证，`third_party/` 仅存只读参考
- 用户可见文案无 mihomo；关于页展示 Clash Meta sidecar 版本与许可证

## 本需求不做

- 云同步、远程配置下发
- 商业闭源双许可
- 把 `third_party/` 参考源码打进安装包

## 依赖

- 全需求的数据落盘与对外文案
- 不是最后一个功能开关，而是持续约束

## 验证

每个切片的 `make ci` / 文案检查都要过。发布前再对 `PRIVACY.md`、`LICENSE`、关于页做一次对照。
