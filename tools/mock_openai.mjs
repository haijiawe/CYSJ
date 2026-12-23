// 本地 mock OpenAI 兼容端点，只用于端到端验证 SSE 链路，不参与发布。
import http from "node:http";

const port = Number(process.argv[2] || 18081);

http
  .createServer((req, res) => {
    // 前端会读 /api/models 展示模型列表，后端再转成上游的 GET /v1/models。
    // mock 不实现的话页面启动就会挂一条 502 资源错误，冒烟测试会判失败。
    if (req.method === "GET" && /^\/(?:v1\/)?models(?:\?|$)/.test(req.url || "")) {
      res.writeHead(200, { "content-type": "application/json" });
      res.end(JSON.stringify({
        object: "list",
        data: [{ id: "mock", object: "model", context_length: 131072 }],
      }));
      return;
    }
    if (req.method !== "POST") {
      res.writeHead(404);
      res.end("not found");
      return;
    }
    let body = "";
    req.on("data", (chunk) => (body += chunk));
    req.on("end", () => {
      res.writeHead(200, {
        "content-type": "text/event-stream",
        "cache-control": "no-cache",
        connection: "keep-alive",
      });
      const delta = (text) =>
        `data: ${JSON.stringify({ choices: [{ delta: { content: text } }] })}\n\n`;
      // 记忆抽取要求严格 JSON 数组；其余请求继续用固定短回复验证流式链路。
      const wantsFacts = body.includes("长期记忆抽取器");
      if (wantsFacts) {
        res.write(
          delta(
            JSON.stringify([
              {
                kind: "fact",
                text: "Lyra 在雨夜守着一间旅店。",
                subject: "character:Lyra",
                importance: 60,
                confidence: 0.9,
              },
            ]),
          ),
        );
        res.write("data: [DONE]\n\n");
        res.end();
        return;
      }
      res.write(delta("Hello"));
      setTimeout(() => {
        res.write(delta(", traveler."));
        res.write("data: [DONE]\n\n");
        res.end();
      }, 120);
    });
  })
  .listen(port, "127.0.0.1", () => {
    console.log(`mock-openai listening on ${port}`);
  });
