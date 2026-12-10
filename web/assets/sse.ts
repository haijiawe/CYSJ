// 前端共享 SSE 读取器。没有 DOM 依赖，既给聊天页也给后台用。
//
// 需要处理三类边界：CRLF、一次 read 只拿到半个事件、流结束时最后一个
// 事件没有空行分隔；另外 TextDecoder 必须 flush，否则尾部多字节字符会丢。
export async function readSSE<T = any>(response: Response, onEvent: (event: T) => void) {
  const reader = response.body!.getReader();
  const decoder = new TextDecoder();
  let buffer = "";

  const dispatch = (block: string) => {
    const data: string[] = [];
    for (const raw of block.split(/\r?\n/)) {
      const line = raw.replace(/\r$/, "");
      if (line.startsWith("data:")) data.push(line.slice(5).trimStart());
    }
    const payload = data.join("\n").trim();
    if (!payload) return;
    try {
      onEvent(JSON.parse(payload) as T);
    } catch (err: unknown) {
      if (err instanceof SyntaxError) {
        console.warn("忽略无法解析的 SSE 事件", err);
      } else {
        throw err;
      }
    }
  };

  while (true) {
    const { value, done } = await reader.read();
    if (done) break;
    buffer += decoder.decode(value, { stream: true });
    let boundary = buffer.search(/\r?\n\r?\n/);
    while (boundary >= 0) {
      const block = buffer.slice(0, boundary);
      const match = buffer.slice(boundary).match(/^\r?\n\r?\n/);
      buffer = buffer.slice(boundary + (match ? match[0].length : 2));
      dispatch(block);
      boundary = buffer.search(/\r?\n\r?\n/);
    }
  }

  // 最后一个事件可能没有空行；decoder 也可能还压着半个 UTF-8 字符。
  buffer += decoder.decode();
  if (buffer.trim()) dispatch(buffer);
}
