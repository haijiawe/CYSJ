# 端到端与 UI 验收

当前随仓库维护的 UI e2e 入口是：

```powershell
node tools/browser-smoke.mjs --base http://127.0.0.1:8081
```

它用 headless Chrome/Edge + CDP，覆盖：

- 主工作台加载、发送一轮、刷新后持久化、后台标签；
- 主界面右侧常驻 Agent（旧 `/agent` 重定向到 `/?agent=1`）、工具计数、右侧内置浏览器分栏打开/iframe 加载/关闭；
- 独立 `/browser` 页面的地址栏、元素列表和状态区；
- 390×844 窄屏无横向溢出；
- TTS/ASR 可用的实例上，用 Chrome 假麦克风真实点开/关闭语音按钮。Linux CI 没有宿主媒体服务时会标记跳过，不假报通过。

CI 里由 `ui`（Linux，页面/布局）和 `ui-windows`（Windows，宿主媒体 + 语音）两个 job 运行。需要真实模型/真实 ComfyUI/真实蓝牙设备的验收不在 CI 里，不能用假设备结果替代。

`E:/GitHub/CYSJ/target` 下的一次性探针（视口测量、单次截图、SSE 手工探针等）是历史诊断脚本，不作为仓库验收资产；可复用的断言已经并入 `tools/browser-smoke.mjs` 和 `tools/smoke-workflows.mjs`。
