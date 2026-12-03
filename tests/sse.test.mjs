import assert from "node:assert/strict";
import { readSSE } from "../web/assets/sse.js";

function responseFrom(chunks) {
  let index = 0;
  const encoder = new TextEncoder();
  const encoded = chunks.map((chunk) => encoder.encode(chunk));
  return {
    body: {
      getReader() {
        return {
          async read() {
            if (index >= encoded.length) return { done: true, value: undefined };
            return { done: false, value: encoded[index++] };
          },
        };
      },
    },
  };
}

const events = [];
await readSSE(
  responseFrom([
    'data: {"type":"delta","text":"你"}\r\n\r\n',
    'data: {"type":"delta","text":"好"}\n\n',
    // 最后一条故意没有空行，并且把一个 UTF-8 字符拆到两次 read 里。
    'data: {"type":"done","text":"',
    '好"}\n',
  ]),
  (event) => events.push(event),
);

assert.deepEqual(events, [
  { type: "delta", text: "你" },
  { type: "delta", text: "好" },
  { type: "done", text: "好" },
]);
console.log("sse parser tests passed");
