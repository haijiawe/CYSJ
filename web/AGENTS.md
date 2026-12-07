# web 目录规则

- 主工作台业务模块放 `assets/app/`，后台放 `assets/backstage/`；不要新建 `utils/`、`common/`、`helpers/` 一类大杂烩目录。
- 页面入口只放 `web/*.html`；新增页面必须同时说明它加载哪个入口脚本和 bundle。
- `assets/dist/` 是 `build-bundles.ps1` 的生成物，禁止手改；改源码后重新构建。
- 新增共享脚本前先确认是否真的跨两个以上页面使用；只服务一个页面的逻辑放对应页面模块。
- 不改 HTML 对 `assets/dist/*` 的加载契约；需要改 bundle 时同步改 `build-bundles.ps1` 和入口引用。
- 门禁：`node --experimental-vm-modules tools/check-esm.mjs`、`node tools/check-boundary.mjs`；有前端改动时再跑 `web/build-bundles.ps1`。
