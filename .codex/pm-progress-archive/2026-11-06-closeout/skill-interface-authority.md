# 第三十八轮 SkillInterface authority

基线eb8627eec，实施前同步a56b0f7a4。dev1/dev2 NO-GO见
code-health-audit-exclusions.md，本轮仅dev3实现。

五生产文件：plugin-service-api types、skill-service-api model、app-server
plugins/catalog processors及TUI chatwidget skills。plugin API唯一持六字段型，
补Eq；skill model保旧公开reexport；完整删除内部struct与三处逐字段map。
生产5+/38-，净减33行；两个inline测试位置新增96行。

零新增symbol/依赖。公开nominal identity改变，skill旧路径额外获得既有
plugin型serde/schema/TS能力，明确接受此成本。clone与Option外层保持，
core snake_case DTO、app core转换、loader校验/全None折叠、remote
normalization、scope转换及错误过滤均不动。

固定reviewer完整Final PASS先于验证。PM复核五文件完整diff，无额外
产品范围。8独立tests PASS：shared2、catalog1、loader5，实际名称：
loads_skill_interface_metadata_from_yaml、accepts_icon_paths_under_assets_dir、
ignores_invalid_brand_color、ignores_default_prompt_over_max_length、
drops_interface_when_icons_are_invalid。不宣称不存在的icon越界拒绝测试。

app-server debug PASS43.26s，CLI debug PASS6m02s。CARGO_INCREMENTAL=0串行，
df22→12GiB，无缓存清理/失败。CLI linker duplicate-symbol/__eh_frame及
future-incompat警告保留，exit0。日志/tmp/skill-interface-validation/。
focused fmt只报catalog两处原有格式差异，均不在本轮diff，源码未为此
修改；原日志/tmp/skill-interface-fmt.log。schema/TS仅静态产物无diff和
属性核对，未生成、不声称动态导出一致。

owner提交9ea0d76c21fbe43ab128269dedd74dfd5f88db8c，PM已Git merge。
本项与第三十九轮一起完成完整Capsule安装225f5ddb/source24564f034，
签名/哈希/进程链及六Done完整基线严格一致。完整交付证据见
skill-dependencies-authority.md。CLI debug不等于独立CLI安装。
