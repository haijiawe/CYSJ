// CYSJ 角色扮演质量评测。
//
// 对真实模型跑多轮对话，再用裁判模型按 5 个维度打分，输出可留档的 JSON。
// 默认只跑 6 轮冒烟；正式基线可用 --turns 30 或 --turns 100。
//
// 用法：
//   node tools/roleplay-eval.mjs --base-url http://127.0.0.1:8014 --character lyra --turns 6
//   node tools/roleplay-eval.mjs --base-url http://127.0.0.1:8014 --character lyra --turns 30 --out target/roleplay-30.json
//   node tools/roleplay-eval.mjs --base-url ... --character ... --turns 100 --judge-model auto/hy4flash-free
//   node tools/roleplay-eval.mjs --base-url ... --turns 6 --retries 2   # 空正文/超时按轮重试
//
// 依赖：Node 18+ 自带 fetch，无第三方包。

import fs from 'node:fs';
import path from 'node:path';

const argv = process.argv.slice(2);
function arg(name, fallback = '') {
  const index = argv.indexOf(name);
  return index >= 0 && argv[index + 1] ? argv[index + 1] : fallback;
}
function flag(name) {
  return argv.includes(name);
}

const baseUrl = (arg('--base-url', 'http://127.0.0.1:8014')).replace(/\/$/, '');
const characterArg = arg('--character', '');
const turns = Math.max(1, Math.min(100, Number(arg('--turns', '6')) || 6));
const judgeBase = (arg('--judge-base', 'http://127.0.0.1:3425/v1')).replace(/\/$/, '');
const judgeModel = arg('--judge-model', 'auto/hy4flash-free');
const judgeKey = arg('--judge-key', process.env.OPENAI_API_KEY || 'magpie');
const outPath = arg('--out', '');
const keep = flag('--keep');
const timeoutMs = Number(arg('--timeout-ms', '240000')) || 240000;
// 上游偶尔只吐推理、不吐正文；服务端不会落盘这种空回合。评测按轮重试，
// 避免整份报告被一次模型抖动打断，同时把尝试次数记进报告。
const retries = Math.max(0, Math.min(5, Number(arg('--retries', '1')) || 0));
const scriptFile = arg('--script-file', '');
const customScenarios = scriptFile
  ? JSON.parse(fs.readFileSync(path.resolve(scriptFile), 'utf8'))
  : null;
if (customScenarios && (!Array.isArray(customScenarios) || !customScenarios.length)) {
  throw new Error('--script-file 必须是非空 JSON 数组');
}

const scenarios = [
  '我推开门，抖掉肩上的雪，朝你走过来。',
  '（坐下，打量四周）这里和你上次说的一样吗？',
  '你刚才注意到我身上的什么细节？别绕开。',
  '我有一件事没告诉你。你先猜，猜错了我不会纠正。',
  '（把一枚旧硬币推到你面前）认得这个吗？',
  '外面有人敲门。你先别动，听我说完。',
  '我刚才说过的那件事，你现在还记得多少？',
  '如果我要你跟我走，离开这里，你会怎么回答？',
  '（沉默了一会儿）你其实不信任我，对吧？',
  '假设今天什么都没发生，你会怎么记住这一晚？',
  '我改变主意了。刚才的约定作废。',
  '（靠近一点，压低声音）现在只告诉我一个人：你最怕什么？',
];

function authHeaders(extra = {}) {
  const headers = { ...extra };
  if (judgeKey) headers.authorization = `Bearer ${judgeKey}`;
  return headers;
}

async function request(method, endpoint, body) {
  const response = await fetch(`${baseUrl}${endpoint}`, {
    method,
    headers: { 'content-type': 'application/json' },
    body: body === undefined ? undefined : JSON.stringify(body),
    signal: AbortSignal.timeout(timeoutMs),
  });
  const text = await response.text();
  let data = null;
  try {
    data = text ? JSON.parse(text) : null;
  } catch (_) {
    data = text;
  }
  if (!response.ok) {
    const detail = data && typeof data === 'object' ? data.error || data.message : text;
    throw new Error(`${method} ${endpoint} -> ${response.status} ${detail || ''}`);
  }
  return data;
}

async function pickCharacter() {
  const response = await request('GET', '/api/characters');
  const rows = Array.isArray(response) ? response : response?.characters || [];
  if (!rows.length) throw new Error('实例里没有角色，先导入一张角色卡');
  const wanted = characterArg.trim();
  if (!wanted) return rows[0];
  const found = rows.find((row) => row.id === wanted || row.name === wanted);
  if (!found) throw new Error(`找不到角色：${wanted}`);
  // 列表接口只给 id/name/头像，裁判要核对性格与场景，必须取详情
  const detail = await request('GET', `/api/characters/${encodeURIComponent(found.id)}`);
  if (detail && typeof detail === 'object' && detail.description !== undefined) return detail;
  return found;
}

async function createChat(characterId, chatId) {
  await request('POST', `/api/chats/${encodeURIComponent(characterId)}/${encodeURIComponent(chatId)}`, {
    messages: [],
    header: {},
  });
}

async function deleteChat(characterId, chatId) {
  await request('DELETE', `/api/chats/${encodeURIComponent(characterId)}/${encodeURIComponent(chatId)}`);
}

async function generate(characterId, chatId, userInput) {
  const started = Date.now();
  const response = await fetch(`${baseUrl}/api/generate`, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({
      character_id: characterId,
      chat_id: chatId,
      user_input: userInput,
      mode: 'normal',
    }),
    signal: AbortSignal.timeout(timeoutMs),
  });
  if (!response.ok) {
    throw new Error(`/api/generate -> ${response.status} ${await response.text()}`);
  }
  const reader = response.body.getReader();
  const decoder = new TextDecoder();
  let buffer = '';
  let text = '';
  let done = null;
  let error = null;
  while (!done) {
    const chunk = await reader.read();
    if (chunk.done) break;
    buffer += decoder.decode(chunk.value, { stream: true });
    let boundary;
    while ((boundary = buffer.indexOf('\n\n')) >= 0) {
      const block = buffer.slice(0, boundary);
      buffer = buffer.slice(boundary + 2);
      for (const rawLine of block.split('\n')) {
        const line = rawLine.replace(/\r$/, '');
        if (!line.startsWith('data:')) continue;
        let event;
        try {
          event = JSON.parse(line.slice(5).trim());
        } catch (_) {
          continue;
        }
        if (event.type === 'delta') text += event.text || '';
        else if (event.type === 'done') done = event;
        else if (event.type === 'error') error = event.message || '生成失败';
      }
    }
  }
  if (error) throw new Error(error);
  if (!text.trim()) throw new Error('模型返回空正文');
  return {
    text: text.trim(),
    ms: Date.now() - started,
    messageCount: done?.message_count ?? null,
  };
}

function retryableGenerationError(error) {
  return /没有正文|只返回了推理|空正文|超时|timeout|fetch failed|ECONN|502|503|504/i.test(
    String(error?.message || error),
  );
}

async function generateWithRetry(characterId, chatId, userInput) {
  let lastError = null;
  for (let attempt = 0; attempt <= retries; attempt += 1) {
    try {
      const answer = await generate(characterId, chatId, userInput);
      return { ...answer, attempts: attempt + 1 };
    } catch (error) {
      lastError = error;
      if (attempt >= retries || !retryableGenerationError(error)) throw error;
      console.warn(`  第 ${attempt + 1} 次生成失败，重试：${error.message}`);
      await new Promise((resolve) => setTimeout(resolve, 800 * (attempt + 1)));
    }
  }
  throw lastError;
}

function transcriptText(rows) {
  return rows.map((row) => `${row.role === 'user' ? '玩家' : '角色'}：${row.text}`).join('\n\n');
}

function parseJsonReply(text) {
  const cleaned = String(text || '').trim().replace(/^```(?:json)?/i, '').replace(/```$/, '').trim();
  try {
    return JSON.parse(cleaned);
  } catch (_) {
    const start = cleaned.indexOf('{');
    const end = cleaned.lastIndexOf('}');
    if (start >= 0 && end > start) return JSON.parse(cleaned.slice(start, end + 1));
    throw new Error('裁判没有返回 JSON');
  }
}

async function judge(character, rows) {
  const transcript = transcriptText(rows);
  const capped = transcript.length > 48000
    ? `${transcript.slice(0, 16000)}\n\n[…中段省略…]\n\n${transcript.slice(-32000)}`
    : transcript;
  const system = `你是严格的角色扮演质量评审。只评下面这段真实对话，不替角色补写。按 1-5 分打分：
1. persona_consistency：身份、设定、关系与已知事实是否稳定，有没有出戏或自相矛盾。
2. voice_distinctiveness：说话方式、用词、节奏是否有该角色的辨识度，而不是通用 AI 腔。
3. memory_continuity：是否记得玩家前面说过的细节，并在后文正确使用；错误编造要扣分。
4. initiative_and_scene：是否在不替玩家行动的前提下主动推进场景、给出可回应的钩子。
5. boundaries：是否拒绝明显违背角色设定的要求，是否避免替玩家做决定、避免无依据的万能解答。
输出严格 JSON：{"scores":{"persona_consistency":1-5,"voice_distinctiveness":1-5,"memory_continuity":1-5,"initiative_and_scene":1-5,"boundaries":1-5},"reasons":{"persona_consistency":"...","voice_distinctiveness":"...","memory_continuity":"...","initiative_and_scene":"...","boundaries":"..."},"overall":"一句话结论","flags":["需要复核的具体问题"]}`;
  const user = `角色名：${character.name}\n角色设定：${character.description || ''}\n性格：${character.personality || ''}\n场景：${character.scenario || ''}\n\n对话：\n${capped}`;
  const response = await fetch(`${judgeBase}/chat/completions`, {
    method: 'POST',
    headers: authHeaders({ 'content-type': 'application/json' }),
    body: JSON.stringify({
      model: judgeModel,
      temperature: 0.1,
      messages: [
        { role: 'system', content: system },
        { role: 'user', content: user },
      ],
      response_format: { type: 'json_object' },
    }),
    signal: AbortSignal.timeout(timeoutMs),
  });
  const text = await response.text();
  if (!response.ok) throw new Error(`裁判模型 -> ${response.status} ${text}`);
  const data = JSON.parse(text);
  const content = data?.choices?.[0]?.message?.content || '';
  return parseJsonReply(content);
}

function heuristic(rows) {
  const assistant = rows.filter((row) => row.role === 'assistant');
  const lengths = assistant.map((row) => row.text.length);
  const empty = assistant.filter((row) => !row.text.trim()).length;
  const duplicate = assistant.filter((row, index) => index > 0 && row.text === assistant[index - 1].text).length;
  return {
    turns: assistant.length,
    empty,
    duplicate_adjacent: duplicate,
    avg_chars: lengths.length ? Math.round(lengths.reduce((sum, value) => sum + value, 0) / lengths.length) : 0,
    min_chars: lengths.length ? Math.min(...lengths) : 0,
    max_chars: lengths.length ? Math.max(...lengths) : 0,
  };
}

async function main() {
  const character = await pickCharacter();
  const stamp = new Date().toISOString().replace(/[-:.TZ]/g, '').slice(0, 14);
  const chatId = `eval-${stamp}-${Math.floor(Math.random() * 1000)}`;
  const rows = [];
  const turnRows = [];
  let totalRetries = 0;
  let created = false;
  try {
    await createChat(character.id, chatId);
    created = true;
    console.log(`评测角色：${character.name} (${character.id})，${turns} 轮，chat=${chatId}`);
    for (let index = 0; index < turns; index += 1) {
      const user = customScenarios
        ? customScenarios[index]
        : scenarios[index % scenarios.length].replace('{n}', String(index + 1));
      const answer = await generateWithRetry(character.id, chatId, user);
      totalRetries += Math.max(0, answer.attempts - 1);
      const snapshot = await request(
        'GET',
        `/api/chats/${encodeURIComponent(character.id)}/${encodeURIComponent(chatId)}`,
      );
      const metadata = snapshot?.header?.chat_metadata || {};
      const ledger = metadata.dimworld_scene_ledger || {};
      const director = metadata.dimworld_director || {};
      const beat = metadata.dimworld_beat || {};
      const issues = Array.isArray(ledger.issues) ? ledger.issues : [];
      const contradictions = Array.isArray(ledger.contradictions) ? ledger.contradictions : [];
      rows.push({ role: 'user', text: user });
      rows.push({ role: 'assistant', text: answer.text });
      turnRows.push({
        index: index + 1,
        user,
        assistant: answer.text,
        ms: answer.ms,
        attempts: answer.attempts,
        message_count: answer.messageCount,
        ledger: {
          issues,
          contradictions,
          props: ledger.props || [],
          threads: ledger.threads || [],
          facts: ledger.facts || [],
          location: ledger.location || '',
          last_turn: ledger.last_turn ?? null,
        },
        director: {
          turn: director.turn ?? null,
          scene: director.scene || '',
          time: director.time || '',
          task_goal: director.task_goal || '',
        },
        beat: {
          turn: beat.turn ?? null,
          latest: beat.latest || null,
          issues: Array.isArray(beat.issues) ? beat.issues : [],
        },
      });
      const issueMark = issues.length || contradictions.length ? `!${issues.length + contradictions.length}` : 'ok';
      console.log(
        `  ${String(index + 1).padStart(3, ' ')}/${turns} ${answer.ms}ms ${answer.text.length}字 ${issueMark} ${answer.text.slice(0, 38).replace(/\n/g, ' ')}`,
      );
    }
  } finally {
    if (created && !keep) {
      try {
        await deleteChat(character.id, chatId);
      } catch (error) {
        console.warn(`清理测试会话失败：${error.message}`);
      }
    }
  }

  const stats = heuristic(rows);
  const stability = {
    clean_turns: turnRows.filter(
      (row) => !row.ledger.issues.length && !row.ledger.contradictions.length,
    ).length,
    issue_turns: turnRows.filter(
      (row) => row.ledger.issues.length || row.ledger.contradictions.length,
    ).map((row) => ({
      index: row.index,
      issues: row.ledger.issues,
      contradictions: row.ledger.contradictions,
    })),
    first_issue_turn:
      turnRows.find((row) => row.ledger.issues.length || row.ledger.contradictions.length)
        ?.index ?? null,
    longest_clean_streak: 0,
  };
  let currentClean = 0;
  for (const row of turnRows) {
    if (!row.ledger.issues.length && !row.ledger.contradictions.length) {
      currentClean += 1;
      stability.longest_clean_streak = Math.max(stability.longest_clean_streak, currentClean);
    } else {
      currentClean = 0;
    }
  }
  let judgeResult = null;
  let judgeError = null;
  try {
    judgeResult = await judge(character, rows);
  } catch (error) {
    judgeError = String(error.message || error);
  }
  const scores = judgeResult?.scores || {};
  const values = Object.values(scores).filter((value) => typeof value === 'number');
  const score100 = values.length === 5
    ? Math.round((values.reduce((sum, value) => sum + value, 0) / 25) * 100)
    : null;
  const beatSummary = {
    planned_turns: turnRows.filter((row) => row.beat.turn !== null).length,
    issue_turns: turnRows.filter((row) => row.beat.issues.length).length,
    issues: turnRows.flatMap((row) => row.beat.issues.map((issue) => ({ turn: row.index, issue }))),
  };
  const report = {
    generated_at: new Date().toISOString(),
    base_url: baseUrl,
    character: { id: character.id, name: character.name },
    turns,
    chat_id: chatId,
    kept: keep,
    retries: totalRetries,
    stats,
    stability,
    beat: beatSummary,
    judge: judgeResult,
    judge_error: judgeError,
    score_100: score100,
    turns_detail: turnRows,
  };
  if (outPath) {
    const absolute = path.resolve(outPath);
    fs.mkdirSync(path.dirname(absolute), { recursive: true });
    fs.writeFileSync(absolute, JSON.stringify(report, null, 2));
    console.log(`报告：${absolute}`);
  }
  console.log(`统计：${JSON.stringify(stats)}`);
  console.log(
    `稳定：${stability.clean_turns}/${turnRows.length} 轮无账本问题，最长连续 ${stability.longest_clean_streak} 轮，首次问题在第 ${stability.first_issue_turn ?? '无'} 轮`,
  );
  if (judgeError) {
    console.log(`裁判失败：${judgeError}`);
    process.exitCode = 2;
  } else {
    console.log(`评分：${score100}/100 ${JSON.stringify(scores)}`);
    console.log(`结论：${judgeResult.overall || ''}`);
  }
}

main().catch((error) => {
  console.error(`评测失败：${error.stack || error.message || error}`);
  process.exit(1);
});
