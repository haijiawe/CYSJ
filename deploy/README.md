# 部署

当前版本是**单用户**服务：一个 `dimworld-cli` 进程、一个 `--data-dir`、一个 `DIMWORLD_TOKEN`。旧的多租户网关、RBAC、`/api/admin/*`、`/metrics` 已移除。

## 直接跑二进制

```bash
./dimworld-cli \
  --data-dir /var/lib/dimworld \
  --web-dir /opt/dimworld/web \
  --host 127.0.0.1 --port 8000
```

配置放 `/etc/dimworld/env`，变量名见 `.env.example`。`DIMWORLD_*` 优先，旧的 `dimworld_*` 仍然兼容。

## systemd

```bash
sudo cp deploy/dimworld.service /etc/systemd/system/
sudo systemctl daemon-reload
sudo systemctl enable --now dimworld
```

## Docker Compose

```bash
cd deploy
cp .env.example .env
# 修改 .env 里的 token、API key、模型
docker compose up -d --build
curl -H "Authorization: Bearer $DIMWORLD_TOKEN" http://127.0.0.1:8000/api/health
```

公网入口用 `deploy/Caddyfile` 的 Caddy 反代；SSE 必须关闭缓冲。

## 历史文件

`docker-compose.tenants.yml`、`docker-compose.infra.yml`、`Caddyfile.tenants`、`postgres-users.sql`、`prometheus.example.yml`、`tenants/` 都是旧多租户/基础设施方案，**不能**直接用于当前二进制。保留它们只为追溯，不要照抄启动命令。
