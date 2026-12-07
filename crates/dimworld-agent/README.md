# dimworld-agent

通用 Agent 运行层。只认识目标、工具、决策、观察和运行轨迹，不依赖角色扮演业务；业务能力通过 `Tool` 注册进来。

## 目录

| 目录/文件 | 负责什么 | 边界 |
| --- | --- | --- |
| `src/lib.rs` | 公开类型、模块清单、re-export | 不放具体实现 |
| `src/mcp/` | MCP 配置加载、stdio/HTTP 客户端、OAuth | 只连宿主显式配置的 server，不让模型决定启动进程 |
| `src/planner.rs` | JSON 决策协议、分层规划器、原生 tool call 规划器 | 不执行工具 |
| `src/run/` | Plan→Act→Observe→Reflect 运行循环、运行轨迹落盘 | 不碰 HTTP/业务存储 |
| `src/sandbox/process.rs` | MCP 子进程 OS 级约束（Windows Job Object 等） | 不是文件/网络沙箱 |
| `src/team.rs` | 多 Agent 并行分工与结果合并 | 不共享成员运行状态 |
| `src/tests.rs` | 运行层/规划器回归测试 | 用脚本化模型，不访问真实模型 |

## 完整源码树

```text
src/
├─ lib.rs
├─ mcp/{mod.rs,config.rs}
├─ planner.rs
├─ run/{runtime.rs,store.rs}
├─ sandbox/process.rs
├─ team.rs
└─ tests.rs
```

## 模块路径

`mcp` 使用目录 `mod.rs`；其余模块用 `#[path]` 保持原模块路径：

```rust
#[path = "mcp/config.rs"]
pub mod mcp_config;

#[path = "run/runtime.rs"]
mod runtime;
```

`crate::mcp`、`crate::mcp_config`、`crate::runtime` 等路径不变。
