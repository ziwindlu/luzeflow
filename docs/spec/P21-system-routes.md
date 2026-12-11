# P21 系统路由表

桌面通过 Tauri 命令 `luzeflow_list_routes` 读取 macOS 内核的两张路由表。`luzeflow_add_ipv4_route` 和 `luzeflow_delete_ipv4_route` 接受目标 CIDR 与网关。命令校验并规范化地址，以固定参数调用系统工具，macOS 负责显示管理员授权提示。

删除时核对应用管理记录与当下的路由。写入命令串行执行，成功后再次读取系统表。应用退出后，已添加的静态路由由系统持有，用户可在后续会话中删除。重启后的列表展示系统实际状态。

测试使用临时目录、内核输出样本和模拟写入。真机读取和需要授权的写入分别验收。[产品需求](../prd/P21-system-routes.md)
