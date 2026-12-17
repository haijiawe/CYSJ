# 架构决策记录（ADR）

本目录保存项目边界、依赖方向、存储与鉴权等长期决策。每条 ADR 必须注明状态（提议 / 已接受 / 已废弃）与生效日期；变更已接受决策时新增一条 ADR 并引用旧记录，不改写历史结论。

现有记录：

- [`0001-architecture-baseline.md`](0001-architecture-baseline.md)：单用户本地优先架构、Rust crate 依赖方向与前端构建边界基线。
- [`0002-api-boundary-slimming.md`](0002-api-boundary-slimming.md)：API 层收敛纯提示词逻辑、拆分路由装配，并给同步 Store 增加阻塞线程池适配。