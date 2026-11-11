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

低风险生产型去重先标记pending_capsule_delivery，随后第50轮完整交付如下。
稳定authority写入project-understanding，无新偏好，agent规则无需改。

## 第五十轮完整安装交付

canonical完整producer（frontend+release app-server）PASS，source
dc52a6f05f7ac4b8bf902ee72aa24cae65c44ee0；
release sha256:4b1b1c5cea4fe3053546b94711f2d2980db5dfa51194ae3684407c1250d8348d。
候选与实际deep strict codesign、entrypoint和manifest app-server hash PASS；
实际capsule.json严格等于候选manifest，app-server SHA256
88c92f73ba3e126a6b198a9f7915e00c9a687a92e4ce7eca6ecff89ad8f047ae。
一次完整restart后selected/externalCurrent/实际路径一致，control548591，
Launcher22263→payload60676→app-server60709，无lastDiagnostic字段，
active /self恢复。restart返回aborted为交接，非失败。

六Done完整snapshot与task_started/user_message/turn_aborted计数严格相等：
dev1 116/1/0、reviewer36/1/0；dev2 128/1/0、reviewer59/1/0；
dev3 119/3/0、reviewer47/1/0。基线在收尾followup后采，无额外唤醒。
证据/tmp/morpheus-round50-{capsule,before,after,control}.json、
processes.txt及build.log。第49轮installed-effective，无pending交付；
同时带入第47/48轮无consumer API退休。未安装独立CLI，不解决稳定外壳问题。
