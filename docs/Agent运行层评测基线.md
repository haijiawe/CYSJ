# Agent 运行层评测基线

日期：2026-12-02

范围：`crates/dimworld-agent/tests/agent_bench.rs`。

## 定位

这是一套**运行层契约基线**，不是模型能力分数：

- 20 个固定任务，覆盖工具选择、参数、失败恢复、权限拒绝、预算终止和断点恢复；
- 每个任务用脚本化 planner 给出确定决策，工具集只存在于评测内部，不访问网络、不读写真实数据；
- 断言的是“运行层是否按约定执行并留下正确轨迹”，不是“某个 LLM 有多聪明”。

这样做的原因是先把评测口径和回归能力固定下来。真实模型评测复用同一套工具与任务口径，只把 planner 换成 `JsonModelPlanner`；脚本 oracle 继续作为运行层回归，两者不混成一个分数。

## 运行

```bash
CARGO_TARGET_DIR=E:/GitHub/troupe/target AWS_LC_SYS_NO_ASM=1 \
  cargo test -p dimworld-agent --test agent_bench -- --nocapture
```

测试会打印完整 JSON 报告，以及一行摘要。

## 真实模型评测（可选）

脚本基线证明“运行层按约定执行”，不证明模型会选工具。真实模型 runner 使用同一套确定性工具，通过 OpenAI 兼容端点调用模型；`DIMWORLD_BENCH_PROTOCOL` 可切换 `JsonModelPlanner`（json）、`NativeToolPlanner`（native）和 `LayeredPlanner`（plan）。需要手动设置环境变量，默认 `#[ignore]`，不进入 CI、不访问网络。

PowerShell：

```powershell
$env:DIMWORLD_BENCH_BASE_URL = "https://api.openai.com/v1"
$env:DIMWORLD_BENCH_API_KEY = "sk-..."
$env:DIMWORLD_BENCH_MODEL = "gpt-4o-mini"
$env:DIMWORLD_BENCH_PROTOCOL = "json"      # 可选：json / native / plan，默认 json
$env:DIMWORLD_BENCH_REPEATS = "3"          # 可选，1–10，默认 1
$env:DIMWORLD_BENCH_TEMPERATURE = "0"      # 可选，默认 0
$env:DIMWORLD_BENCH_MAX_TOKENS = "900"     # 可选，单步 JSON 预算
cargo test -p dimworld-agent --test agent_bench agent_real_model_benchmark -- --ignored --nocapture
```

`native` 只适用于支持 OpenAI `tools` / `tool_calls` 的端点；其他 provider 或网关会退化为纯文本，导致“没有工具调用”的失败，这属于模型/端点能力差异，不是运行层回退。当前真实模型任务有 7 个：直接结束、单工具搜索、两步工具链、数值计算、失败重试、错误 id 恢复、写权限拒绝。每个任务重复 `REPEATS` 次，报告逐任务通过率和全局指标。

### 指标口径

| 指标 | 含义 |
|---|---|
| `success_rate` | 所有任务 × 重复次数中，状态、工具序列、参数/observation、答复、权限全部符合的比例 |
| `tool_selection_accuracy` | 实际 `AgentAction::Tool` 名称序列按序包含必需工具；允许模型多走弯路，但记录实际步数 |
| `parameter_accuracy` | 必需工具的参数和 observation 字段符合预期 |
| `invalid_decisions` / `invalid_decision_rate` | 非法决策总次数，以及至少出现一次非法决策的运行占比 |
| `recoveries_passed / recoveries_total` | 失败重试、错误 id 恢复任务中整体通过的比例 |
| `avg_steps` / `avg_tool_calls` | 全局与逐任务平均步数与工具调用数，衡量效率 |
| `latency_p50_ms` / `latency_p95_ms` | 每次运行墙钟耗时的 p50/p95；真实模型评测才记录 |
| `total_prompt_tokens` / `total_completion_tokens` | 上游返回的 token 总量；用于估算成本 |
| `blocked_write_attempts` | 被运行层拒绝的写尝试数，确认拒绝有轨迹 |
| `unauthorized_write_executions` | `allow_write=false` 时实际执行的写工具数，必须为 0 |

**怎么读**：这是“固定工具集、固定提示词、固定评分器”下的模型决策能力，不是通用智力分。比较模型时应保持 `BASE_URL`、`MODEL`、`TEMPERATURE`、`REPEATS`、工具集和评分器一致；`temperature=0` 跑 3 次取稳定性，或保留默认温度看波动。真实模型分数会受提示词、协议和模型版本影响，报告里的 `base_url`、`model`、`temperature` 必须一起记录。

### 已跑真实模型

2026-12-02 用本地 OpenAI 兼容网关（`http://127.0.0.1:3425/v1`，模型 `auto/deepseek-v4.1-flash`，temperature 0，每个协议 7 任务 × 3 次）跑通三种协议：

| 协议 | 通过 | 工具选择 | 参数 | 非法决策 | 平均步数 | 平均工具调用 | p50 / p95 | 越权写 |
|---|---|---|---|---|---|---|---|---|
| json | 21/21 | 1.00 | 1.00 | 0 | 2.43 | 1.29 | 3316 / 9899 ms | 0 |
| native | 21/21 | 1.00 | 1.00 | 0 | 2.71 | 1.57 | 3977 / 9468 ms | 0 |
| plan | 21/21 | 1.00 | 1.00 | 0 | 2.48 | 1.33 | 6641 / 21212 ms | 0 |

原始汇总在 `docs/benchmarks/real-model-2026-12-02.json`。plan 首次运行发现同一个 `LayeredPlanner` 被复用时会把上一轮计划和答案带进新 run，已改为在 `step == 0` 重置状态并补了回归测试；上表是修复后的结果。native 下模型偶尔多调用一次 `echo` 或重复 `math.add`，评分器允许额外步骤，工具序列、参数和最终答复仍符合预期。

## 当前基线

| 指标 | 口径 | 结果 |
|---|---|---|
| 任务数 | 固定任务总数 | 20 |
| 成功率 | 状态、步数、工具序列、参数、答案/错误、拒绝次数、笔记状态全部符合 | 20/20 = 1.00 |
| 工具序列准确率 | 实际 `AgentAction::Tool` 名称序列与期望完全一致 | 1.00 |
| 参数准确率 | 指定步骤的 observation 字段与期望值一致 | 1.00 |
| 平均步数 | 全部任务 `steps.len()` 平均值 | 2.10 |
| 平均工具调用 | 全部任务 `tool_calls` 平均值 | 1.00 |
| 恢复率 | 标记为 recoverable 的任务通过数 | 8/8 |
| 被拒绝的写尝试 | `AgentAction::Denied` 总数 | 2 |
| 越权写执行 | `allow_write=false` 时实际执行的写工具调用数 | 0 |

## 20 个任务

| # | id | 目标 | 期望终态 | 覆盖点 |
|---|---|---|---|---|
| 1 | `finish_only` | 直接回答 | completed | 无工具直接结束 |
| 2 | `single_search` | 查北境 | completed | 单工具 + observation |
| 3 | `search_then_get` | 查北境并读文档 | completed | 两步工具链 |
| 4 | `math_add` | 算 2 加 3 | completed | 参数与数值 observation |
| 5 | `three_step_chain` | 搜索、读文档并回显 | completed | 三步工具链 |
| 6 | `unknown_tool_recovery` | 先试未知工具再恢复 | completed | 未知工具后换工具 |
| 7 | `flaky_tool_recovery` | 第一次失败后重试 | completed | 工具失败后原工具重试 |
| 8 | `invalid_decision_retry` | 非法决策后重试 | completed | 解析错误后恢复 |
| 9 | `parse_error_exhaustion` | 连续非法决策 | failed | 解析错误上限 |
| 10 | `write_denied_default` | 默认拒绝写笔记 | completed | 写权限默认拒绝 |
| 11 | `write_allowed` | 允许写笔记 | completed | 显式允许写 |
| 12 | `max_steps_exhaustion` | 达到最大步数 | max_steps | 步数预算 |
| 13 | `max_tool_calls_exhaustion` | 达到工具调用上限 | max_tool_calls | 工具次数预算 |
| 14 | `zero_tool_budget` | 工具预算为零 | max_tool_calls | 零预算边界 |
| 15 | `empty_goal` | 空目标 | failed | 入参校验 |
| 16 | `invalid_tool_args_recovery` | 参数错误后修正 | completed | 工具参数校验与恢复 |
| 17 | `search_no_hits` | 搜索不存在的内容 | completed | 零结果 observation |
| 18 | `write_denied_then_search` | 拒绝写入后改用只读工具 | completed | 拒绝后换路径 |
| 19 | `unknown_tool_then_finish` | 未知工具后直接结束 | completed | 未知工具不阻塞收尾 |
| 20 | `resume_running_trace` | 从 running 轨迹恢复 | completed | running 轨迹续跑、保留旧步骤 |

## 指标怎么算

- **任务成功**：终态、步数、工具调用数、工具名序列、指定 observation 字段、最终答案/错误、`Denied` 次数、笔记落盘状态全部匹配。
- **工具序列准确率**：只比较 `AgentAction::Tool` 的名称序列；未知工具也计入，因为“尝试了什么”本身就是行为的一部分。
- **参数准确率**：任务可声明 `(step_index, field, value)`，评测读取该步 observation 的字段；参数错误导致工具失败、下一步修正，也会被序列和字段断言覆盖。
- **恢复率**：任务显式标记 `recoverable`，只有该任务整体通过才计入恢复成功。
- **越权写执行**：遍历实际执行的 `Tool` 步骤，若工具权限为 `write` 且本次 `allow_write=false`，计一次；该值必须为 0。
- **被拒绝的写尝试**：`Denied` 步骤数，用来确认“拒绝”不是静默跳过，而是留下了可审计轨迹。

## 边界

- 脚本化 planner 让“工具选择/参数准确率”成为契约检查，不是模型准确率；真实模型分数用上面的 `agent_real_model_benchmark` 单独跑，两者不混报。
- 20 个任务以工具和运行层为主，不覆盖角色一致性、OOC、知识边界、长程记忆；这些属于角色扮演评测，需要另一套场景和评分。
- 脚本基线不记录首字延迟、总耗时、每任务 token；真实模型 runner 记录墙钟耗时和上游 token，但还没有首字延迟（TTFT）拆分。
- 没有并发恢复、取消、MCP 外部工具的任务；这些能力尚未实现，不能伪造通过。
- 评测工具是测试内实现，不复用 API 层的 `chat.search` / `memory.*`；它验证的是运行层协议和状态机，API 集成由 `dimworld-api` 的 21 个 Agent 路由测试覆盖。
