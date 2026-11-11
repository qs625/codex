# 第四十七轮 authority audit

三固定dev在de551a2f4只读审计，无编辑/验证/cache动作，历史素材保留。

dev1 NO-GO：chatCompat唯一predicate，五模块九生产调用，trim、
Windows分隔符、尾slash及精确basename仍有真实职责；删除收益0。
relatedThreadContext命中历史NO-GO，不重做库存；threadSelectionPolicy
涉及hydration/retry/compact恢复，不把真实gate当冗余防御。

dev2 NO-GO：shell_support::build_sandbox_command唯一生产caller在
process_manager，但Result保真实空command拒绝及PTY展示映射。
SandboxAttemptExt::env_for持network snapshot/真实sandbox transform，
不是identity DTO adapter；改inherent约10行收益不足，不立项。
ToolError typed错误与展示String桥命中历史第三十九轮门禁，未重开。
未运行测试，不把现integration冒称空输入/映射全覆盖。

dev3唯一晋升：EffectiveSkillRoots只有定义/impl/reexport，无consumer；
effective_skill_roots仅四manager测试，生产用effective_plugin_skill_roots。
PM复核符号库存后接受workspace public Rust API收窄，不承诺repo外兼容。
严格API load_outcome/lib及两manager测试四文件，删除旧trait/path-only投影，
测试直断言已有PluginSkillRoot并保path/plugin_id；补active/排序矩阵，
保first-wins断言。独立review PASS先于验证，需PM窗口。
SkillConfigLayerStackOrdering两方向均有真实caller，NO-GO。

这些结论仅覆盖各自明确闭包，不是全前端/exec/plugin不可达证明。

## 实施收尾

dev3 commit4795c8b6bd25da13ff20db0436fcb1f13210bd20已Git merge。
严格四文件，生产净减30行，测试+42/-8，总净增4行。
真实生产投影主体零改；原first-wins断言保留，新增active/disabled/error
及不同path排序回归，四manager断言直用生产投影并明确非空plugin_id。
固定reviewer完整Final PASS先于fmt/Cargo，验证后无代码修改。
四文件fmt check PASS（stable配置nightly选项warning保留），API lib5PASS，
四manager filter各1PASS/217filtered，共9独立tests；app-server debug
41.62s PASS。df60→58GiB，无cache动作/CLI/扩测/失败重跑。
日志/tmp/retire-effective-skill-roots-
{fmt,api,manager-default,manager-remote,manager-disabled,manager-invalid,build,df}.log。
既有linker __eh_frame及proc-macro-error2兼容性提示保留。

删除的API无生产caller，测试与源码边界验证已足够；无运行行为变化，
无需Capsule/restart，无pending_capsule_delivery，当前桌面仍4c595aec。
不承诺repo外Rust API源码兼容，不声称广域plugin/CLI/安装态覆盖。
无新用户偏好，agent规则无需改变；稳定authority写入project-understanding。
