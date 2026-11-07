# 第三十三轮：ToolName 与 plugin mention authority

## 范围与审查

两项均严格五文件，固定 reviewer Final PASS，PM 检查最终 diff。
MCP schema 命中仅为测试 fixture，NO-GO 见 audit-exclusions。

ToolName owner_dev 提交 `d419d39df8e0b4f9623ddd3e06d7693ec3027703`，已 Git merge。
protocol::ToolName::to_flat_name 是唯一 Cow 投影；删除 thread/tool 两份完整
helper 和独占 imports，三调用直接使用。None 借用原 name，Some（含空串）
Owned 且直接拼接。Display/serde/构造/Ord 不变，临时值立即 into_owned。
新增一个 public 方法是明确接受的 API 成本。五文件 +49/-33。

collector 移入 skill-service-api::injection，plugin-service 保旧公开 re-export，
thread 删除完整模块并直接复用。无新增依赖/schema；保持 sigil/path/case、
capability 顺序、重复 capability 及 whole-value clone。五文件 +138/-100。

## 验证

均在 owner checkout、review PASS 后以 CARGO_INCREMENTAL=0 串行执行。

ToolName：4 tests PASS：

- protocol flat_names_preserve_text_ownership_and_display_parity：1 test / 9 输入，
  literal、Cow variant、None 指针、UTF8、Display parity。
- codex-tool-service schedule_display_is_limited_to_schedule_tools：1 test。
- thread-service memory_usage::tests：2 tests。
- app-server debug build PASS；五文件 focused rustfmt check、diff check PASS。

日志 `/tmp/tool-name-{protocol,schedule,memory,app-server,rustfmt}.log`。
不声称 hook event/metric E2E；未跑三 crate 全 suites。

collector：API injection 24 tests 与 plugin mentions 9 tests PASS（包含旧公开路径
五 collector cases）；thread-service check、app-server debug PASS。
提交 `c534d1c16` 已 Git merge。合计37 tests。
日志 `/tmp/dev2-plugin-collector-{api,plugin,thread-check,app-build,fmt}.log`。
focused fmt 初次 exit1，新 reexport 排序修正并重新 review PASS；
其余 plugin/thread imports 是原基线差异，保留，不称整体 fmt PASS。
无加载/availability/恢复广域执行，不把编译当作行为 E2E。

## 容量

ToolName 从 4.5GiB 开始，memory 前后 1.5/1.4GiB，debug 后 2.1GiB；
无 ENOSPC、无 owner cache 清理。collector 验证期间 PM 精确回收以下已完成、
control 未引用的 incoming staging 副本，各约463MiB：

- network-tui-1794015966467
- shell-preview-migration-1794017722871
- cold-listener-fix-1793982430220

仅删除 incoming，保留 artifacts current/previous、Seed 和 source/user assets。
回收时 free 从约1.5GiB到2.4GiB（并发验证占用变化包含在读数中）。

## 安装

待完整 canonical Capsule；当前 installed 仍 27a532d5/source52be719bc。
