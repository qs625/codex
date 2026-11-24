# 冷首 turn 归因（fresh process，按 process_uuid 隔离）

本目录是「冷首 turn 200–400ms」的**只读归因**产物：脚本、原始数据、结论。
不含产品代码改动。

## 用法

```sh
# 一次跑完：5 个全新进程 × 2 个 arm × 每个 6 turn
FIXTURE_DIR=~/.morpheus/sessions/2026/11/24/rollout-2026-11-24T15-16-53-01a20c6a-2a4c-7131-a789-9a68f07948a6 \
APP_SERVER_BIN=~/.morpheus/source_workspace-dev/codex-rs/target/debug/app-server \
SAMPLES=5 TURNS=6 ARMS=no-mcp,mcp python3 run_matrix.py

python3 analyze.py            # 阶段 p50 / 区间，按 arm 分组
```

单个样本：

```sh
FIXTURE_DIR=<session 目录或 rollout.jsonl> APP_SERVER_BIN=<app-server> \
PROBE_HOME=/tmp/probe TURNS=1 ARM=no-mcp python3 probe.py
```

## 隔离手段

- 每个样本一个**全新 app-server 进程**，`--listen stdio://`。
- 独立 `HOME` / `CODEX_HOME` / `MORPHEUS_HOME` / `TMPDIR`，互不污染。
- rollout 复制进隔离 home，只改写 `cwd` / `model_provider`，其余字节保持原样。
- 模型指向本地 mock provider（`http://127.0.0.1:<port>/v1`），
  因此 `first_provider_ms` 是纯本机时间，不含网络。
- 事件从 **stderr** 解析（隔离 home 里 SQLite log 层只放行窄 target 集合）。
  每个样本的 `process_uuid` 字段单独记录，**不做跨进程聚合**。

## arm 说明

| arm | 含义 |
| --- | --- |
| `no-mcp` | 无 `[mcp_servers]`。隔离 MCP 对冷首 turn 的贡献 |
| `mcp` | 配 `rea` + `computer_use` 两个真实 MCP server |

两个 arm 的 `build_hooks` 都只有 ~2.8ms，因为隔离 home 里没有真实安装的
plugin 集合（见下文「无法在隔离 home 复现的部分」）。

## 关键数据（2026-11-24，5 样本，debug 构建）

### 冷首 turn 的 handler（ack）

| 指标 | no-mcp | mcp |
| --- | --- | --- |
| `ack_ms` | 253.6 [238.2–323.5] | 274.2 [268.5–346.4] |
| `resume_load_ms` | 253.6 | 258.6 |
| ├ `resume_full_read_ms` | 65.4 | 65.1 |
| ├ `resume_full_repair_ms` | 186.0 | 188.0 |
| │ └ `resume_cold_resume_thread_ms` | 182.2 | 183.8 |
| └ `resume_load_config_ms` | 2.2 | 2.2 |
| `resume_apply_metadata_ms` | 3.4–5.5 | 3.5–4.9 |

### 首 token（ack 之后）

| 指标 | no-mcp | mcp |
| --- | --- | --- |
| `first_provider_ms` | 1418 [1274–2369] | 3212 [3031–3648] |
| 稳态 turn `ack_ms` | 27.7 [20.3–30.1] | 29.1 [20.3–36.5] |

**ack 几乎不随 MCP 变化；首 token 随 MCP 翻倍。**

### 首 token 前的串行段（instrumented 单样本，debug）

`turn` span busy ≈ 890ms，其中 `run_sampling_request` 只占 87ms：

| 段 | ms |
| --- | --- |
| `record_context_updates_and_set_reference_context_item` | 155–521 |
| └ `record_conversation_items` | 115 |
| └ `persist_rollout_items(TurnContext)` | 57 |
| `run_user_prompt_submit_hooks` | 116–222 |
| `run_pre_sampling_compact` | 7–9 |
| `built_tools`（无 MCP） | 0–3 |

## 无法在隔离 home 复现的部分

真实安装每进程首 turn 的 `build_hooks_plugin_sources` 是 36–146ms
（`~/.morpheus/logs_2.sqlite`，18/69 行 > 1ms，全部集中在每进程首个 turn）。
隔离 home 里只有 ~0.5ms，因为 curated plugin 树
（`~/.morpheus/.tmp/plugins`，95MB / 64 个 plugin.json）没有完整复刻，
plugin 解析走了「not installed」快速失败路径。

结论：plugin 冷扫描是**每进程一次性**成本，不是每 turn 成本；
它属于 dev-3 的 plugin 缓存区域，不在本任务改动范围内。

## 已知局限

- debug 构建，绝对值高于 release；比较应看同一构建下的 arm 间差异。
- `no-mcp#1` 首 token 2369ms 是离群值（其余 1237–1446ms），已在区间内保留，
  未剔除。
- usage/context-usage 成本（约 100ms/read）属于 dev-2 的
  `perf/context-usage-cache`，本目录不重复归因。
