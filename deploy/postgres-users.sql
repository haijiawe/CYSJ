-- Troupe 多用户目录（Postgres）。
-- 应用只读这张表；建表/授权由部署方执行。
--
--   psql "$TROUPE_USERS_POSTGRES" -f deploy/postgres-users.sql
--
-- 相对 data_dir 会按 troupe-cli 的当前工作目录解析；生产建议写绝对路径。
--
-- token 列现在推荐存摘要，不要存明文：
--   troupe-cli --hash-token '你的长随机令牌'
-- 输出形如 sha256:<64 hex>，整串填进 token 即可；旧明文行仍兼容，
-- 启动时会提示还有多少明文令牌需要迁移。客户端仍然提交原始令牌，
-- 数据库里的摘要本身不能当 Bearer 凭据。
-- 连接串用 sslmode=require（或 verify-full）开启 TLS；只有本机/受控内网
-- 才用 sslmode=disable。

CREATE TABLE IF NOT EXISTS troupe_users (
    id                text PRIMARY KEY,
    name              text NOT NULL DEFAULT '',
    token             text NOT NULL UNIQUE,
    data_dir          text NOT NULL,
    role              text NOT NULL DEFAULT 'owner'
                      CHECK (role IN ('owner', 'editor', 'viewer')),
    daily_token_limit bigint
                      CHECK (daily_token_limit IS NULL OR daily_token_limit >= 0),
    disabled          boolean NOT NULL DEFAULT false,
    created_at        timestamptz NOT NULL DEFAULT now(),
    updated_at        timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS troupe_users_enabled_idx
    ON troupe_users (id)
    WHERE disabled = false;

-- 示例：只读访客。先本地生成摘要，再把输出粘进 SQL；不要提交明文或真实凭据。
--   troupe-cli --hash-token 'replace-with-a-long-random-token'
-- INSERT INTO troupe_users (id, name, token, data_dir, role)
-- VALUES ('viewer', '访客', 'sha256:<粘贴生成的 64 位 hex>', '/srv/troupe/data/viewer', 'viewer');
