# 第三十九轮 skill dependencies authority

dev3基线33022f582，严格两生产文件：skill-service-api model与app catalog。
内部SkillDependencies/SkillToolDependency改为core公开reexport；catalog复用
已有app From。生产6+/28-净减22，两个inline测试新增91行。

零新增symbol/依赖。接受公开nominal及新增serde/schema/TS trait成本，
保原model::*公开路径、Eq和clone时点。app独立wire/schema/TS/feature
类型及TUI反向桥不动；loader required-string顺序、空tools折叠、env
筛选与顺序、scope错误/过滤均保持。没有env collector直接测试，附近
mention parser测试不能替代其覆盖。

固定完整review及格式增量Final PASS先于验证。3独立tests各1PASS：
skill_dependencies_tests、skills_to_info_preserves_dependency_presence_fields_and_order、
loader::tests::loads_skill_dependencies_metadata_from_yaml。catalog literal
断言None/Some(empty)/全字段与稀疏字段、空字符串、重复及顺序。
日志/tmp/skill-dependencies-validation/{identity,catalog,loader}.log。

fmt本轮行修正后增量review PASS；catalog原两处baseline用HEAD原文
复现，日志/tmp/skill-dependencies-fmt-baseline.log，不称全文件fmt全绿。
schema/TS现有产物静态无diff，未动态生成。TUI check PASS4m17s，
app debug PASS42.28s。df12→10.102→15.789GiB，未触10GiB停止线，
CARGO_INCREMENTAL=0串行，无dev缓存动作。

owner提交df11999039e331460b9fa6ceea29afaa814d5105，PM已Git merge。
完整Capsule与第三十八轮一起交付，当前installed仍2daacd71。
PM核control无pendingActivation且current/previous/Seed均在其他路径后，
仅回收13个>7天且未被control引用的incoming暂存，恢复约5GiB；
清单/tmp/skill-cleanup-staging-reclaimed.json，开发缓存及用户素材未动。
