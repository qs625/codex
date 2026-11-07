# 第四十八轮 authority audit

三个固定dev基线9c092c69d，tracked clean；素材保留，只读阶段无Cargo/
fmt/build/tests/cache/reviewer动作。

dev1 NO-GO：utility筛选命中历史门禁。fuzzy-match补有限声明/caller核对后
命中Round25；五TUI模块九调用，Unicode大小写索引/subsequence/score仍真实，
无新退休证据。不是本轮TUI全面库存。

dev2 NO-GO：SearchArgs::into_request与storage格式错误包装均命中历史完整
NO-GO；独立schema/default/clamp与错误surface、不同诊断prefix继续保留。
本轮仅定位/历史筛选，不声称新完整caller/test库存。

dev3推荐A：mcp-service/src/lib.rs的McpConnectionStartParams及
start_mcp_connection_runtime无生产或测试caller；唯一作用是15字段move进
API McpConnectionRuntimeStartRequest后factory.start.await。真实factory在
connection_manager，service/session bootstrap/refresh/connectors均直接用API。
PM复核定义及符号库存后授权仅单文件删除与独占imports，接受workspace
public Rust API收窄，不承诺repo外兼容。auth/environment helper、deps、
startup token/取消/刷新/错误/approval/host-owned Apps等真实路径全部不改。
固定reviewer PASS先于单文件fmt check及app-server debug验证；不新增镜像测试。

次选B为API/concrete McpToolCallOutcome双DTO与service identity mapping，
约10行收益、三文件，旧公开路径可API reexport。未授权实施、不捆绑A；
ApprovedMcpToolCallOutcome是独立阶段类型，不能类推删除。
