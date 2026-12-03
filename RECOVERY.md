# CYSJ 恢复工作区（2026-12-03）

## 这是什么

这是从现有残留物拼出的恢复工作区，不是原始 Git 仓库的完整还原。

- `crates/`、`examples/`、`Cargo.toml`、`Cargo.lock`：来自云主机 `/home/user/troupe-src` 的旧后端源码备份，时间约 2026-12-01 00:59，原 crate 名为 `troupe-*`；本目录已把目录名和文本标识替换为 `dimworld-*`。
- `web/`：当前本机从浏览器缓存恢复的 38 个前端文件，不是 Git 源码快照。
- `crates/dimworld-agent/`、部分 `dimworld-api` 文件：从本会话轨迹的最后一次 Write 内容覆盖，属于尽力重建，不保证与删除前完全一致。
- `runtime/dimworld-cli.exe`：当前还能运行的 36,297,728 字节后端二进制副本，仅作运行兜底，不是源码。

## 已知缺口

- 原始 `E:\GitHub\CYSJ\.git` 不存在；本地历史 Git bundle 已在早先清理中删除，未找到可接回的原始提交历史。
- 云主机备份没有 `web`、没有 `.git`、没有 `dimworld-agent`、没有 `/api/agent` 相关代码，且使用的是旧 `troupe-*` 命名。
- 轨迹重建只覆盖 101 个文件，且记录到 447 处 Edit 冲突；不是无损源码恢复。
- `crates/dimworld-api/src/agent.rs` 等只存在 Read/Edit 记录、没有完整 Write 的文件仍缺失或只能靠旧代码补位。
- 数据目录里的 `index.sqlite3` 业务表 `chats=0`、`messages=0`；库共 12,410 页、11,850 个空闲页，未检出用户聊天正文，原始用户数据尚未恢复。

## 构建状态

在 Windows 上执行：

```powershell
cargo check --offline --locked
```

当前失败点是 `aws-lc-sys` 的 MSVC/NASM 构建环境，不是 Rust 语法错误；本机没有可用的 NASM/VS 开发者环境。换到 Linux 或补齐 VS Build Tools + NASM 后再验证。

## 安全边界

- 本目录是新建的恢复副本，没有覆盖 `E:\GitHub\CYSJ` 现有文件。
- 原始数据库与 WAL 的只读副本在 `E:\GitHub\CYSJ-recovery-20261203\data-state-raw`，不要在原库上做写入或 VACUUM。
