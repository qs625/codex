# 第五十六轮 orphan regression 恢复

沿第54轮新线索，评估基线08386b7f9，实施基线2922a16b3。
PM派发“ff2922a16b3”缺空格造成dev2停报，已纠正为fast-forward到
2922a16b3，无对象缺失/新ff ref。三个固定checkout，素材保留。

## exec process

dev1四旧断言均缺live等价覆盖；真实owner unified_exec_process。
UnknownProcess/StdinClosed各要求WriteToStdin+exited，first failure保
network denied；early旧mock首read已exited，不能证明wake。
新fixture先running-read Notify握手→queue exit17→watch wake→同constructor
返回立即exited/code17，read count2/cancel/no failure，无sleep或返回后poll。
原150ms grace、生产函数/manifest/API/deps均不改。

完整及3处排版增量review PASS。PM先clean dev1 target56files/9.4KiB，
再显式cargo cow hydrate source dev3/codex-rs→destination dev1/codex-rs，
无overlay；日志/tmp/round56-dev1-{cache-clean,hydrate}.log。
4tests实际PASS/35filtered，test0.15s/compile1m27s；
app-server debug PASS1m34s。df54→51GiB，后无cache/CLI/扩测。
fmt仅本轮无差异，整文件仍baseline imports/combine_output_receivers排版债，
不称整文件fmt绿。日志/tmp/round56-dev1-fmt-{check,final}.log、
process-tests.log、app-debug.log。linker/依赖warnings保留。
commit77ba61a73adeb1cb7031792cb5b980d8a58db85d已Git merge，
严格两文件201+/164-净增37，旧orphan完整退休，非净减优化。
mock仅证明adapter状态，极端调度停顿仍可触原grace，不称真实transport覆盖。

## memory startup 评估与授权

旧1001行fixture四项不能直接删/接线。前三项有独有startup集成覆盖：
A→B max1选集淘汰/branch-summary/raw、8day旧/6day新剪枝、
无stage1输入仍prune；均需真实start/DB claim/sync/prune/diff prompt/
受控agent完成/ownership重验/reset/succeed，不以局部单测替代。
dev2严格start.rs cfg接线+新start_tests.rs，旧orphan暂保留。

第四旧fake每次读thread tier，与真实adapter持启动时supplied snapshot不同。
PM确认启动snapshot contract，不改生产为构造后实时重读；dev3单文件真实
adapter测试base config None/supplied snapshot Fast→context Fast，
真实ModelService内存catalog，host panic-on-use，不能fake结果自证。
不声称turn override→caller采样→memory完整链；现model请求tier测试也不证明它。
前三及第四均已独立静态review PASS。
仅在四项实际承接后授权退休旧memory orphan。无产品/依赖/schema修改。

前三项commit3c5861e9c464f58a3a7b8431c868f2fd74bcc36c已Git merge。
严格start.rs cfg接线4行+新start_tests329行，共333新增，无旧orphan删除。
fixture仅offline stage1/metrics及受控外部agent，意外stage1 stream panic。
真实start/DB/租约/phase2均执行；四类产物断言与完成前SkippedRunning、
完成后SkippedCooldown保持，两个10s timeout未调。
完整及格式增量review PASS；初fmt layout非零原日志保留，最终fmt PASS。
focused3PASS/65filtered，compile46.98s/test0.31s；app debug PASS27.53s。
日志/tmp/dev2-memory-startup-{fmt-check,fmt-final,tests,app-build}.log。
df51→49GiB，无cache/CLI/扩测/重跑。既有linker/依赖提示保留，
不称广域恢复/真实provider端到端覆盖。纯测试无需Capsule/restart。

真实adapter commita8bf15f9450f16cef10792daaa91d1117e50dee0已Git merge，
唯一memory_service_wiring.rs新增89行cfg tests，生产零改。真实ModelService
离线catalog，consolidation host panic-on-use，adapter返回supplied Fast而非
base None，并保Low reasoning。完整与3换行增量review PASS；
fmt-fixed PASS，模块实际5PASS/594filtered（4原+1新增），test1.62s/
compile1m08s，app debug PASS40.12s。日志
/tmp/memory-startup-tier-snapshot-{fmt,fmt-fixed,test,build,df}.log。
df最低46GiB、最终47GiB（先报46为中途，已纠正），无cache/CLI/扩集成。
不声称完整override→caller采样→memory链；初fmt失败及既有warnings保留。

delete-only commit4c695f1a193c032209e1f14becb0ece563b94a82已Git merge，
唯一删除startup_tests.rs1001行；固定reviewer核四项承接及零接线Final PASS，
仅diff check，不重复Cargo/fmt。所有测试提交已在main。
本轮实际12独立tests=exec4+startup3+adapter模块5（含既有4），
新增可执行回归8项，三owner app debug均PASS。测试源码合计净减542行：
exec+37、startup+333、adapter+89、旧harness-1001；生产语义零改动。
两旧orphan已退休，不留queued evidence/待交付；无需Capsule或restart。
installed仍0b3c9188/source f3897d4d4，不将测试merge冒充新安装。
稳定snapshot/test ownership已更新，无新用户偏好，agent规则无需变动。
