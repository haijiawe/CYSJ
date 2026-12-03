# 租户令牌目录

`docker-compose.tenants.yml` 把本目录只读挂到网关的 `/etc/dimworld/tenants`。
网关按目录名识别租户，所以必须存在 `alice/`、`bob/` 这类子目录；数据在
Docker named volume 里，不在这个目录。

每个租户放两个文件（不要提交真实令牌）：

- `alice.token`：owner/admin 令牌，内容必须与 `deploy/.env` 的 `ALICE_TOKEN` 一致；
- `alice.roles.json`（可选）：追加 viewer/editor/admin 令牌。

从示例复制：

```bash
cp alice.token.example alice.token
cp alice.roles.json.example alice.roles.json   # 可选
```

`alice.roles.json` 的格式：

```json
{
  "viewer": ["只读令牌"],
  "editor": ["可写普通业务数据的令牌"],
  "admin": ["额外管理员令牌"]
}
```

令牌只能包含 ASCII 字母、数字和 `- _ . ~`，且所有租户之间必须唯一。
