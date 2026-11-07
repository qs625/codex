# 第三十五轮：TOML fingerprint authority

基线d9acfabbc；另外两候选NO-GO与理由见audit-exclusions。
owner_dev四文件：hooks discovery/manifest、Cargo.lock、config-state
fingerprint inline tests。hooks删完整version_for_toml+canonical_json副本，
直接使用既有公开authority，API新增0。直接依赖+config-state/-sha2，
生产闭包新增crate0：已有hooks→thread-service-api→config-state；
无反向hooks生产边/循环，sha2仍由真实owner传递持有。

共享生产算法不改，包括to_value→Null、sorted keys/get条件、array次序、
to_vec→default、SHA256字节及小写hex前缀。normalized hook identity、
env替换前hash时点、trust比较及I/O不动。不删config origins/兼容reexport，
不增缓存/fused traversal。预期是少一份算法，不是少计算次数。

固定review完整Final PASS，最终normalized golden补充Final PASS；
PM已检查最终四文件diff。literal goldens用独立Python sorted compact UTF8
JSON/SHA256核对，日期按真实TOML serde marker对象，hook event按真实
pre_tool_use、matcher覆盖和None省略；不使用共享helper生成expected。
serde failure fallback保持静态原样，不造注入框架，不声称动态触发。

最小验证：config-state fingerprint、hooks discovery tests、hooks check、
app-server debug，以及精确loaded-session trust集成
config_batch_write_updates_hook_trust_for_loaded_session。验证中，尚未提交/
合并/安装；当前installed22d1cc66/sourcef408d4c0f。free约58GiB。
