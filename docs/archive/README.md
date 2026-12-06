# 归档：未接入的 SSO 与后台残片

这里保存的是**不参与编译、不参与页面加载**的历史文件，只用于保留实现参考。

- `sso.rs`：内置 OIDC SSO 的未完成实现和测试。它没有出现在 `crates/dimworld-api/src/lib.rs` 的 `mod` 列表里，也没有挂路由。要恢复 SSO 时，必须先补配置、会话模型、回调路由和测试，再移回 crate；不要直接 `mod sso;` 就宣称支持 SSO。
- `backstage-fragments/groups-view.js`、`worlds.js`：首行是 HTML/模板残片，不是合法 ES 模块，后台页面也不加载它们。保留是为了避免丢失旧界面代码；不要在 `check-esm` 或 `node --check` 里把它们当活动模块。

归档不等于功能完成。当前对外能力仍以 `README.md`、`docs/使用说明.md` 和实际路由为准。
