# CLAUDE.md

本项目通用规则只维护在根目录 [`AGENTS.md`](AGENTS.md)。开始修改前先完整读取该文件，按其中的仓库地图、硬规则和验证门禁执行；本文件不复制第二份通用规则。

Claude Code 专属入口：本地门禁优先运行 `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1`；前端改动后运行 `powershell -ExecutionPolicy Bypass -File web/build-bundles.ps1`。