# 第四十九轮 MCP call outcome

沿第四十八轮B候选，由同dev3在8f61cbbbd实施，commit
4012fadf52654754ae3692a6a89393f9b2c88041已Git merge。
严格flow/lib/service三文件，API定义唯一，旧concrete公开路径保reexport，
service原await直接返回，删除同型两字段move。生产净减9，测试新增11，
总15+/13-，不声称总行数下降。API/deps/schema不改。

flow handle唯一生产caller为service，API trait消费者tool-service的
result/wall_time投影保留；ApprovedMcpToolCallOutcome为独立阶段，原样保留。
错误、disabled/approval skip、event/metric/auth/执行与async时点不变。
root private imports未删，核child crate/super/group/alias/glob消费。
固定reviewer完整Final PASS先于验证。首次fmt仅新identity签名换行失败，
原日志保留；该行修正后同reviewer增量PASS，fmt-fixed PASS无baseline差异。

CARGO_INCREMENTAL=0 flow tests实际3PASS/0FAIL/146filtered，含2原行为测试
与旧公开路径→API型identity编译断言；profile36.60s/执行0.00s。
app-server debug PASS25.04s，diff check PASS，df58→57GiB。
日志/tmp/share-mcp-call-outcome-{fmt,fmt-fixed,test,build,df}.log。
stable fmt nightly选项与既有linker/依赖兼容提示保留，无源码warning/error。
无cache/CLI/扩测；不声称广域auth/I/O/安装态覆盖。

低风险生产型去重标记pending_capsule_delivery，等待后续完整批次；
当前installed仍4c595aec/source d4ada65b6，不称本轮安装生效。
稳定authority写入project-understanding，无新偏好，agent规则无需改。
