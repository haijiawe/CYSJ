# CYSJ 源码追回盘点（2026-12-03）

## 结论

不是“全丢了”，也不是“全追回”。

- 已有一份 **199 个 Git 跟踪文件**的混合恢复基线，位于 `E:\GitHub\CYSJ-hybrid-20261203`。
- 其中 **53 个 Rust 文件、38,320 行**；**45 个文件语法完整**，8 个仍是截断/碎片。
- 当前前端 **38/38 个文件可访问**，这是从浏览器缓存恢复的完整可运行版本。
- 旧后端有 **31 个 Rust 文件、30,262 行**，但只是 2026-12-01 的 `troupe-*` 旧版。
- 最新 Agent HTTP 层仍是最大缺口：`crates/dimworld-api/src/agent.rs` 应有 **1,461 行**，轨迹里只读到 **967 行**，**494 行没有找回**；`dimworld-api/src/lib.rs` 仍是旧版，没有 Agent 路由。

**按文件数看，Rust 源码约 85% 语法完整；按“最新 Agent 可运行”看，还差最后一层 HTTP 接线和几个碎片文件。**

## 1. 现有源码规模

统计口径：排除 `.git`、`target`、日志与截图；行数按 UTF-8 文本行统计。

| 类别 | 文件数 | 行数 | 说明 |
|---|---:|---:|---|
| Rust | 53 | 38,320 | 49 个 crate 内文件 + 4 个 examples |
| JavaScript | 46 | 8,885 | 含前端 `web/assets` 与工具脚本 |
| CSS | 8 | 5,287 | 前端样式 |
| HTML | 8 | 2,115 | 主舞台、Agent、后台等页面 |
| MJS | 6 | 852 | 浏览器冒烟、ESM 检查等 |
| TOML | 18 | 318 | workspace 与 crate 清单 |

Rust 文件按 crate：

| crate | 文件数 | 行数 |
|---|---:|---:|
| `dimworld-agent` | 13 | 6,172 |
| `dimworld-api` | 17 | 12,977 |
| `dimworld-cli` | 1 | 415 |
| `dimworld-contract` | 1 | 588 |
| `dimworld-core` | 2 | 3,302 |
| `dimworld-domain` | 1 | 3,214 |
| `dimworld-ext` | 1 | 275 |
| `dimworld-llm` | 1 | 1,196 |
| `dimworld-prompt` | 2 | 4,229 |
| `dimworld-sdk` | 1 | 342 |
| `dimworld-services` | 2 | 1,311 |
| `dimworld-store` | 7 | 3,904 |

## 2. 来源拆解

| 来源 | Rust 文件 | 行数 | 可信度 |
|---|---:|---:|---|
| 云主机旧后端基线（含改名/适配修改） | 31 | 30,143 | 中：真实旧源码，但不是最新 |
| 轨迹中原样恢复 | 10 | 6,587 | 较高：内容与轨迹一致 |
| 轨迹补读/重建 | 12 | 1,590 | 中低：有截断和拼接风险 |

另外有 102 个轨迹重建文件（21 个 Rust、11,830 行）保存在 `E:\GitHub\CYSJ-reconstructed-20261203`，记录到 447 处 Edit 冲突；它是混合工程的来源之一，不是独立完整工程。

## 3. 完整性分层

### A. 已可运行/可验证

- 前端：`E:\GitHub\CYSJ\web` 共 38 个文件、561,085 字节；38/38 静态访问返回 200，1440 控制台无 error/warn。
- 后端二进制：`dimworld-cli.exe` 可启动 8012；`/api/server`、`/api/settings` 正常，但数据目录为空。
- 核心 crate：`dimworld-domain`、`dimworld-contract`、`dimworld-prompt`、`dimworld-store`、`dimworld-ext` 的 `cargo check` 通过。

### B. 有源码但还不能整体编译

- **45/53 个 Rust 文件语法完整**；8 个仍是碎片：
  - `dimworld-agent/src/planner.rs`（25 行，实际应为约 674 行）
  - `dimworld-agent/src/tests.rs`（36 行，开头就是 `);`）
  - `dimworld-api/src/aux_stream.rs`（45 行）
  - `dimworld-prompt/src/world_info.rs`（11 行）
  - `dimworld-store/src/{characters,groups,settings,usage}.rs`（4–26 行）
- `dimworld-agent/src/process_sandbox.rs` 已从轨迹重新拼回 **1,389 行**并通过语法检查，替换了原先 1,403 行的截断版本。

### C. 关键缺口

1. **`crates/dimworld-api/src/agent.rs` 缺失**
   - 轨迹最后一次读取显示文件总长 **1,461 行**。
   - 已能拼出前 **967 行**（约 66%）。
   - 尾部 **494 行**没有 Read/Write 记录，当前无法无损恢复。
2. **`crates/dimworld-api/src/lib.rs` 是旧版**
   - 当前 2,754 行，grep 不到 Agent 路由。
   - 最新版的 `/api/agent/*` 路由注册、状态字段和模块声明没有完整回来。
3. **Agent crate 不能整体通过检查**
   - `planner.rs`、`tests.rs` 是尾部碎片；`process_sandbox.rs` 已修复，但其他碎片仍在。
   - 完整 `cargo check -p dimworld-agent` 仍会先被 `aws-lc-sys` 的 Windows NASM/MSVC 环境挡住，尚未进入 Rust 语法检查阶段。
4. **原始 `.git` 仍未找回**
   - 新仓库是 `recovery-2026-12-03` 分支，不是原始历史。

## 4. 怎么理解“追回多少”

- **按文件数**：53 个 Rust 文件中 45 个语法完整，约 **85%**。
- **按行数**：38,320 行已落地；至少还缺 `agent.rs` 尾部 494 行，加上 planner/tests 等碎片，真实缺口约 **1,000–1,500 行**。
- **按层次**：
  - 核心域/存储/提示词：**基本齐**；
  - 旧 API/CLI：**大部分在**；
  - 最新 Agent 运行层：**约八成**；
  - 最新 Agent HTTP 层：**最大缺口**；
  - 前端：**当前缓存版本 100% 可访问**。

## 5. 下一步优先级

1. 从轨迹继续拼 `agent.rs` 的 968–1,461 行，优先找 `Read`/`Write` 的尾部记录。
2. 恢复 `dimworld-api/src/lib.rs` 的 Agent 路由声明，把 `agent_approval`、`aux_stream`、`agent` 模块接回去。
3. 修 `planner.rs`、`tests.rs` 两个碎片，至少让 `dimworld-agent` 进入 Rust 语法检查。
4. 解决 `aws-lc-sys` 的 NASM/MSVC 构建环境，再跑完整 `cargo check`。
5. 继续在外部备份、编辑器历史、NTFS 未分配空间中找原始 `.git` 和 `stage-final-data`。

## 6. 边界说明

- 这不是原始 Git 仓库的无损还原。
- 旧后端来自云主机 2026-12-01 备份，和最新 CYSJ 有明显代差。
- 轨迹重建存在 447 处 Edit 冲突；同一文件可能混入不同时间点的片段。
- 用户数据只恢复了 SQLite 旧页/WAL 中的 41 个 chats、3,401 条 messages 候选，不是原始聊天 JSONL。
