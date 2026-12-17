#!/usr/bin/env node
// CYSJ 端到端工作流冒烟测试。
//
// 默认自己启动一个隔离实例（临时数据目录），不会碰 8014 的用户数据；
// 覆盖世界书、角色、单聊、场景、记忆、预设、群聊、小说项目、备份、
// Agent 工具目录/画像、真实模型生成，以及可选的本地媒体桥。
//
// 用法：
//   node tools/smoke-workflows.mjs --local-skills /path/to/fake-skills
//   node tools/smoke-workflows.mjs --base-url http://127.0.0.1:8014
//
// 不传 --base-url 时默认使用仓库 target/release 或 target/debug 下的
// dimworld-cli，不再依赖作者机器上的绝对路径。

import { spawn } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const binaryName = process.platform === 'win32' ? 'dimworld-cli.exe' : 'dimworld-cli';
function firstExisting(paths) {
  return paths.find((candidate) => fs.existsSync(candidate)) || '';
}

const argv = process.argv.slice(2);
function arg(name, fallback = '') {
  const index = argv.indexOf(name);
  return index >= 0 && argv[index + 1] ? argv[index + 1] : fallback;
}
const baseUrl = arg('--base-url').replace(/\/$/, '');
const port = Number(arg('--port', '8017'));
const exe = arg(
  '--exe',
  process.env.DIMWORLD_EXE
    || firstExisting([
      path.join(repoRoot, 'target', 'release', binaryName),
      path.join(repoRoot, 'target', 'debug', binaryName),
    ]),
);
const webDir = arg('--web-dir', path.join(repoRoot, 'web'));
const localSkills = arg('--local-skills', process.env.SMOKE_LOCAL_SKILLS || '');
const apiBase = arg('--api-base', 'http://127.0.0.1:3425/v1');
const apiKey = arg('--api-key', 'magpie');
const model = arg('--model', 'auto/hy4flash-free');
const withAgent = arg('--with-agent', '1') !== '0';
const stamp = new Date().toISOString().replace(/[-:.TZ]/g, '').slice(0, 14);
const suffix = `${stamp}${Math.floor(Math.random() * 1000)}`;

let child = null;
let tempDir = '';
let agentWorkspace = '';
let base = baseUrl;
const results = [];
let failures = 0;
let voiceWav = null;

function log(message) {
  process.stdout.write(`${message}\n`);
}

async function step(name, fn, { optional = false } = {}) {
  const started = Date.now();
  try {
    const detail = await fn();
    results.push({ name, ok: true, ms: Date.now() - started, detail });
    log(`PASS ${name}${detail ? ` :: ${detail}` : ''}`);
    return detail;
  } catch (error) {
    if (optional) {
      results.push({ name, ok: true, skipped: true, ms: Date.now() - started, detail: String(error.message || error) });
      log(`SKIP ${name} :: ${error.message || error}`);
      return undefined;
    }
    failures += 1;
    results.push({ name, ok: false, ms: Date.now() - started, detail: String(error.stack || error) });
    log(`FAIL ${name} :: ${error.message || error}`);
    return undefined;
  }
}

function assert(condition, message) {
  if (!condition) throw new Error(message);
}

async function waitForHealth(timeoutMs = 60000) {
  const deadline = Date.now() + timeoutMs;
  let last = '';
  while (Date.now() < deadline) {
    if (child && child.exitCode !== null) {
      throw new Error(`服务提前退出，exit=${child.exitCode}`);
    }
    try {
      const response = await fetch(`${base}/api/health`, { signal: AbortSignal.timeout(2000) });
      if (response.ok) {
        const body = await response.json();
        if (body.ok) return body;
      }
      last = `HTTP ${response.status}`;
    } catch (error) {
      last = String(error.message || error);
    }
    await new Promise((resolve) => setTimeout(resolve, 350));
  }
  throw new Error(`等待 ${base} 健康检查超时：${last}`);
}

async function request(method, pathname, body, { timeout = 30000, contentType = '' } = {}) {
  const headers = {};
  let payload;
  if (Buffer.isBuffer(body)) {
    headers['content-type'] = contentType || 'application/octet-stream';
    payload = body;
  } else if (body !== undefined) {
    headers['content-type'] = 'application/json';
    payload = JSON.stringify(body);
  }
  const response = await fetch(`${base}${pathname}`, {
    method,
    headers,
    body: payload,
    signal: AbortSignal.timeout(timeout),
  });
  const bytes = Buffer.from(await response.arrayBuffer());
  const text = bytes.toString('utf8');
  let data = text;
  if ((response.headers.get('content-type') || '').includes('application/json')) {
    try {
      data = text ? JSON.parse(text) : null;
    } catch {
      data = text;
    }
  }
  if (!response.ok) {
    const detail = typeof data === 'string' ? data.slice(0, 500) : JSON.stringify(data).slice(0, 500);
    throw new Error(`${method} ${pathname} -> ${response.status} ${detail}`);
  }
  return { status: response.status, data, bytes, headers: response.headers };
}

async function streamAsr(wav, timeoutMs = 90000) {
  if (typeof WebSocket !== 'function') throw new Error('当前 Node 没有 WebSocket，无法测流式 ASR');
  if (!wav || wav.length < 100) throw new Error('没有可推流的 WAV');
  const pcm = wav.subarray(44);
  const wsUrl = `${base.replace(/^http/, 'ws')}/api/asr/stream?language=Chinese`;
  const ws = new WebSocket(wsUrl);
  ws.binaryType = 'arraybuffer';
  const events = [];
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => {
      try { ws.close(); } catch { /* ignore */ }
      reject(new Error(`流式 ASR 超时，events=${JSON.stringify(events.slice(-5))}`));
    }, timeoutMs);
    ws.onopen = async () => {
      try {
        for (let offset = 0; offset < pcm.length; offset += 6400) {
          ws.send(pcm.subarray(offset, Math.min(pcm.length, offset + 6400)));
          await new Promise((done) => setTimeout(done, 80));
        }
        ws.send('end');
      } catch (error) {
        clearTimeout(timer);
        reject(error);
      }
    };
    ws.onmessage = (event) => {
      const text = typeof event.data === 'string'
        ? event.data
        : Buffer.from(event.data).toString('utf8');
      let payload;
      try { payload = JSON.parse(text); } catch { return; }
      events.push(payload);
      if (payload.type === 'done') {
        clearTimeout(timer);
        try { ws.close(); } catch { /* ignore */ }
        resolve({
          final: String(events.filter((item) => item.type === 'final').at(-1)?.text || '').trim(),
          partials: events.filter((item) => item.type === 'partial').length,
          events,
        });
      }
    };
    ws.onerror = () => {
      clearTimeout(timer);
      reject(new Error('流式 ASR WebSocket 出错'));
    };
  });
}

async function runAgentStream(goal, { allowNetwork = false } = {}) {
  const response = await fetch(`${base}/api/agent/run/stream`, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({
      goal,
      profile: 'general',
      max_steps: 3,
      max_tool_calls: 1,
      allow_write: true,
      allow_network: allowNetwork,
      allow_filesystem: true,
    }),
    signal: AbortSignal.timeout(180000),
  });
  if (!response.ok) throw new Error(`agent stream -> ${response.status} ${await response.text()}`);
  const reader = response.body.getReader();
  const decoder = new TextDecoder();
  let buffer = '';
  let finished = null;
  while (!finished) {
    const { done, value } = await reader.read();
    if (done) break;
    buffer += decoder.decode(value, { stream: true });
    let index;
    while ((index = buffer.indexOf('\n\n')) >= 0) {
      const chunk = buffer.slice(0, index);
      buffer = buffer.slice(index + 2);
      for (const rawLine of chunk.split('\n')) {
        const line = rawLine.replace(/\r$/, '');
        if (!line.startsWith('data:')) continue;
        const event = JSON.parse(line.slice(5).trim());
        if (event.type === 'approval_required') {
          const approval = await request(
            'POST',
            `/api/agent/runs/${event.run_id}/approvals/${event.approval_id}`,
            { approve: true },
          );
          assert(approval.data.approve === true, `${event.tool} 审批未通过`);
        }
        if (event.type === 'finished') finished = event.run;
      }
    }
  }
  if (!finished) throw new Error('Agent 流式运行没有返回 finished');
  return finished;
}

async function main() {
  if (!baseUrl) {
    if (!exe) {
      throw new Error(
        '未找到 dimworld-cli：请先 cargo build --release，或用 --exe / DIMWORLD_EXE 指定二进制。',
      );
    }
    tempDir = fs.mkdtempSync(path.join(os.tmpdir(), 'cysj-smoke-'));
    agentWorkspace = path.join(tempDir, 'agent');
    fs.mkdirSync(agentWorkspace, { recursive: true });
    const args = [
      '--data-dir', tempDir,
      '--web-dir', webDir,
      '--host', '127.0.0.1',
      '--port', String(port),
      '--provider', 'custom',
      '--api-base', apiBase,
      '--api-key', apiKey,
      '--model', model,
      '--agent-workspace', agentWorkspace,
    ];
    if (localSkills) args.push('--local-skills', localSkills);
    child = spawn(exe, args, { stdio: ['ignore', 'pipe', 'pipe'], windowsHide: true });
    let logs = '';
    child.stdout.on('data', (chunk) => { logs += chunk.toString(); });
    child.stderr.on('data', (chunk) => { logs += chunk.toString(); });
    child.once('exit', (code) => {
      if (code !== 0 && code !== null) log(`[server exit ${code}]\n${logs.slice(-2000)}`);
    });
    base = `http://127.0.0.1:${port}`;
    try {
      await waitForHealth();
    } catch (error) {
      log(`[server logs]\n${logs.slice(-4000)}`);
      throw error;
    }
  }
  log(`CYSJ smoke base=${base} media=${localSkills ? 'local-skills' : 'none'}`);

  const settings = await request('GET', '/api/settings');
  const services = settings.data.services || {};
  // 工具数量随本地技能、媒体能力和后续新增工具变化；默认只校验目录可用
  // 和关键工具存在，避免把某一台机器的旧构建数量写死。需要精确断言时显式
  // 传 --expect-tools N。
  const expectedTools = Number(arg('--expect-tools', '0')) || 0;
  const ids = {
    world: `smoke-world-${suffix}`,
    preset: `smoke-preset-${suffix}`,
    chat: `smoke-chat-${suffix}`,
    groupChat: `smoke-group-chat-${suffix}`,
    novel: '',
    backup: '',
    characterA: '',
    characterB: '',
    group: '',
    memory: '',
  };

  await step('健康检查与静态页面', async () => {
    const health = await request('GET', '/api/health');
    assert(health.data.ok === true, 'health.ok 不是 true');
    const root = await request('GET', '/');
    assert(root.status === 200 && root.bytes.length > 1000, '首页为空');
    const legacy = await fetch(`${base}/agent`, { redirect: 'manual' });
    const legacyLocation = legacy.headers.get('location') || '';
    assert([301, 302, 303, 307, 308].includes(legacy.status), `旧 /agent 未重定向：HTTP ${legacy.status}`);
    assert(legacyLocation.endsWith('/?agent=1'), `旧 /agent 重定向目标不对：${legacyLocation}`);
    const shell = await request('GET', '/agent-shell.html');
    const html = shell.bytes.toString('utf8');
    assert(shell.status === 200, 'agent-shell.html 不是 200');
    assert(html.includes('id="agentProfile"'), 'agent-shell.html 缺少 id="agentProfile"');
    assert(!html.includes('<script'), 'agent-shell.html 不应包含独立页面脚本标签');
    const script = await request('GET', '/assets/dist/agent.bundle.js');
    assert(script.status === 200 && script.bytes.length > 1000, 'agent.bundle.js 不可用');
    return 'health + / + /agent 重定向 + agent-shell 片段 + agent.bundle.js';
  });

  await step(`工具目录与画像${expectedTools ? `（期望 ${expectedTools}）` : ''}`, async () => {
    const all = await request('GET', '/api/agent/tools');
    assert(all.data.all_count > 0, '工具目录为空');
    if (expectedTools) {
      assert(all.data.all_count === expectedTools, `all_count=${all.data.all_count}，期望 ${expectedTools}`);
    }
    const names = new Set(all.data.tools.map((tool) => tool.name));
    for (const required of ['worldbook.read', 'worldbook.patch', 'character.read', 'character.patch',
      'story.check', 'rag.search', 'memory.consolidate', 'chapter.read', 'chapter.patch', 'outline.patch',
      'translate']) {
      assert(names.has(required), `缺少工具 ${required}`);
    }
    if (localSkills) {
      for (const required of ['image.generate', 'tts.speak', 'image.edit', 'asr.transcribe', 'ocr.extract']) {
        assert(names.has(required), `缺少媒体工具 ${required}`);
      }
    }
    const mediaTools = (services.tts ? 1 : 0) + (services.asr ? 1 : 0) + (services.image ? 2 : 0);
    const profileNames = ['roleplay', 'creator', 'engineering', 'general'];
    const profileCounts = {};
    for (const profile of profileNames) {
      const response = await request('GET', `/api/agent/tools?profile=${profile}`);
      assert(response.data.count > 0, `${profile} 工具画像为空`);
      profileCounts[profile] = response.data.count;
    }
    assert(
      profileCounts.engineering >= profileCounts.roleplay,
      `工程画像 ${profileCounts.engineering} 不应少于角色扮演 ${profileCounts.roleplay}`,
    );
    return `all=${all.data.all_count}，画像 ${JSON.stringify(profileCounts)}，媒体工具 ${mediaTools}`;
  });

  await step('世界书 CRUD + 导出', async () => {
    const book = {
      entries: {
        0: {
          key: ['灯塔'], keysecondary: [], comment: '烟测灯塔',
          content: '北境灯塔的守夜人叫岚舟。', constant: true, selective: true,
        },
      },
    };
    await request('POST', `/api/worlds/${encodeURIComponent(ids.world)}`, book);
    const loaded = await request('GET', `/api/worlds/${encodeURIComponent(ids.world)}`);
    assert(loaded.data.entries['0'].content.includes('岚舟'), '世界书内容未落盘');
    const updated = { entries: { ...loaded.data.entries, 0: { ...loaded.data.entries['0'], content: '北境灯塔的守夜人叫岚舟，他每晚点亮航道。' } } };
    await request('PUT', `/api/worlds/${encodeURIComponent(ids.world)}`, updated);
    const list = await request('GET', '/api/worlds');
    assert(list.data.includes(ids.world) || list.data.some((item) => item.name === ids.world), '世界书未出现在列表');
    const exported = await request('GET', `/api/worlds/${encodeURIComponent(ids.world)}/export`);
    assert(exported.bytes.toString('utf8').includes('每晚点亮航道'), '世界书导出内容不对');
    return ids.world;
  });

  await step('角色创建/读取/更新/导出', async () => {
    const makeCard = (name, description) => ({
      name, description, personality: '冷静、敏锐', scenario: '北境灯塔',
      first_mes: '风把门吹开了。', mes_example: '', creator_notes: 'smoke',
      system_prompt: '', post_history_instructions: '', alternate_greetings: [],
      group_only_greetings: [], regex_scripts: [], tags: ['smoke'], creator: 'smoke',
      character_version: '1', avatar: null, voice: null, raw: {},
    });
    const a = await request('POST', '/api/characters', makeCard(`SmokeAlpha${suffix}`, '守夜人'));
    ids.characterA = a.data.id;
    const b = await request('POST', '/api/characters', makeCard(`SmokeBeta${suffix}`, '旅人'));
    ids.characterB = b.data.id;
    assert(ids.characterA && ids.characterB, '角色 id 为空');
    const one = await request('GET', `/api/characters/${encodeURIComponent(ids.characterA)}`);
    assert(one.data.name.startsWith('SmokeAlpha'), '角色读取失败');
    one.data.personality = '冷静、敏锐、偶尔温柔';
    await request('PUT', `/api/characters/${encodeURIComponent(ids.characterA)}`, one.data);
    const after = await request('GET', `/api/characters/${encodeURIComponent(ids.characterA)}`);
    assert(after.data.personality.includes('温柔'), '角色更新未生效');
    const list = await request('GET', '/api/characters');
    assert(list.data.some((item) => item.id === ids.characterA), '角色不在列表');
    const exported = await request('GET', `/api/characters/${encodeURIComponent(ids.characterA)}/export`);
    assert(exported.bytes.length > 100, '角色导出为空');
    return `${ids.characterA} + ${ids.characterB}`;
  });

  await step('单聊写入/读取/搜索/时间线/上下文/消息编辑/分支/向量', async () => {
    assert(ids.characterA, '角色创建失败，无法继续单聊');
    const chat = {
      header: { character_name: 'SmokeAlpha', user_name: 'User', create_date: new Date().toISOString() },
      messages: [
        { name: 'User', is_user: true, is_system: false, send_date: new Date().toISOString(), mes: '你今晚会点亮灯塔吗？', extra: {}, swipes: [], swipe_id: 0, swipe_info: [] },
        { name: 'SmokeAlpha', is_user: false, is_system: false, send_date: new Date().toISOString(), mes: '会。北境的船需要那束光。', extra: {}, swipes: [], swipe_id: 0, swipe_info: [] },
      ],
    };
    await request('POST', `/api/chats/${encodeURIComponent(ids.characterA)}/${ids.chat}`, chat);
    const loaded = await request('GET', `/api/chats/${encodeURIComponent(ids.characterA)}/${ids.chat}`);
    assert(loaded.data.messages.length === 2, '单聊消息数不对');
    const search = await request('GET', `/api/chats/search?q=${encodeURIComponent('灯塔')}`);
    assert(JSON.stringify(search.data).includes(ids.chat), '聊天搜索没有命中');
    const timeline = await request('GET', `/api/chats/${encodeURIComponent(ids.characterA)}/${ids.chat}/timeline`);
    assert(timeline.status === 200, '时间线失败');
    const context = await request('POST', `/api/chats/${encodeURIComponent(ids.characterA)}/${ids.chat}/context`, { user_input: '今晚风很大。' });
    assert(context.data && typeof context.data === 'object', '上下文预览为空');
    await request('PATCH', `/api/chats/${encodeURIComponent(ids.characterA)}/${ids.chat}/messages/0`, { mes: '你今晚还会点亮灯塔吗？' });
    const afterEdit = await request('GET', `/api/chats/${encodeURIComponent(ids.characterA)}/${ids.chat}`);
    assert(afterEdit.data.messages[0].mes.includes('还会'), '消息编辑未生效');
    await request('POST', `/api/chats/${encodeURIComponent(ids.characterA)}/${ids.chat}/branch`, { message_index: 1, name: `${ids.chat}-branch` });
    const branchId = `${ids.chat}-branch`;
    const branch = await request('GET', `/api/chats/${encodeURIComponent(ids.characterA)}/${branchId}`);
    assert(branch.data.messages.length >= 2, '分支聊天为空');
    const indexed = await request('POST', `/api/chats/${encodeURIComponent(ids.characterA)}/${ids.chat}/vectors/index`);
    assert(indexed.data.entries >= 1, '向量索引条目为 0');
    const hits = await request('POST', `/api/chats/${encodeURIComponent(ids.characterA)}/${ids.chat}/vectors/search`, { query: '灯塔', top_k: 3 });
    assert(Array.isArray(hits.data.hits) && hits.data.hits.length >= 1, '向量检索没有命中');
    return `${ids.chat}，${indexed.data.entries} 条向量，${hits.data.hits.length} 条命中`;
  });

  await step('场景状态写入/读取', async () => {
    assert(ids.characterA, '角色创建失败，无法继续场景');
    const state = { location: '北境灯塔', present: [ids.characterA], recent_events: ['风暴逼近'], notes: '灯油只剩半桶' };
    await request('PUT', `/api/chats/${encodeURIComponent(ids.characterA)}/${ids.chat}/state`, { scene: state, beliefs: [] });
    const loaded = await request('GET', `/api/chats/${encodeURIComponent(ids.characterA)}/${ids.chat}/state`);
    assert(loaded.data.scene?.location === '北境灯塔' && loaded.data.scene?.notes === '灯油只剩半桶', '场景状态未落盘');
    return '北境灯塔 · 风暴逼近';
  });

  await step('长期记忆写入/召回/更新/删除', async () => {
    assert(ids.characterA, '角色创建失败，无法继续记忆');
    const record = {
      scope: { type: 'character', character_id: ids.characterA },
      subject: `character:${ids.characterA}`,
      kind: 'fact', text: '岚舟每晚点亮北境航道。', importance: 80, confidence: 0.9,
      visibility: 'shared', tags: ['smoke'], source: { chat_kind: '', character_id: ids.characterA },
    };
    const created = await request('POST', '/api/memory', record);
    ids.memory = created.data.record.id;
    assert(ids.memory, '记忆 id 为空');
    const recalled = await request('POST', '/api/memory/recall', { scope: record.scope, query: '灯塔', limit: 5 });
    assert(JSON.stringify(recalled.data).includes('岚舟'), '记忆召回没有命中');
    const overview = await request('GET', '/api/memory/overview');
    assert(overview.status === 200, '记忆概览失败');
    record.id = ids.memory;
    record.text = '岚舟每晚点亮北境航道，风暴天也不例外。';
    await request('PUT', `/api/memory/${encodeURIComponent(ids.memory)}`, record);
    await request('DELETE', '/api/memory', { scope: record.scope, id: ids.memory });
    return ids.memory;
  });

  await step('预设 CRUD', async () => {
    await request('POST', '/api/presets', { name: ids.preset, preset: {} });
    const loaded = await request('GET', `/api/presets/${encodeURIComponent(ids.preset)}`);
    assert(loaded.data && typeof loaded.data === 'object', '预设读取失败');
    await request('PUT', `/api/presets/${encodeURIComponent(ids.preset)}`, { temperature: 0.7 });
    const after = await request('GET', `/api/presets/${encodeURIComponent(ids.preset)}`);
    assert(Number(after.data.temperature) === 0.7, '预设更新未生效');
    return ids.preset;
  });

  await step('群聊创建/成员/会话/场景', async () => {
    assert(ids.characterA && ids.characterB, '角色创建失败，无法继续群聊');
    const group = await request('POST', '/api/groups', {
      name: `SmokeGroup${suffix}`, members: [ids.characterA, ids.characterB],
      scene_name: '北境灯塔', scenario: '风暴夜，两人在灯塔里',
    });
    ids.group = group.data.id;
    assert(ids.group, '群 id 为空');
    const loaded = await request('GET', `/api/groups/${encodeURIComponent(ids.group)}`);
    assert(loaded.data.members.length === 2, '群成员数不对');
    const greetings = await request('GET', `/api/groups/${encodeURIComponent(ids.group)}/greetings`);
    assert(greetings.status === 200, '群开场白接口失败');
    await request('POST', `/api/groups/${encodeURIComponent(ids.group)}/chats`, { chat_id: ids.groupChat });
    const chat = await request('GET', `/api/groups/${encodeURIComponent(ids.group)}/chats/${ids.groupChat}`);
    assert(chat.data.header, '群会话没有 header');
    await request('PUT', `/api/groups/${encodeURIComponent(ids.group)}/chats/${ids.groupChat}/state`, {
      scene: {
        day: 3, time_of_day: '夜晚', location: '北境灯塔', present: [ids.characterA, ids.characterB],
        recent_events: ['风暴逼近'], notes: '群场景',
      },
      beliefs: [],
    });
    const state = await request('GET', `/api/groups/${encodeURIComponent(ids.group)}/chats/${ids.groupChat}/state`);
    assert(state.data.scene?.location === '北境灯塔', '群场景状态未落盘');
    return `${ids.group}/${ids.groupChat}`;
  });

  await step('群聊真实回合生成', async () => {
    if (process.env.SMOKE_LLM === '0') return 'SMOKE_LLM=0，跳过';
    assert(ids.group && ids.groupChat && ids.characterA, '群聊创建失败，无法继续生成');
    const generated = await request('POST', `/api/groups/${encodeURIComponent(ids.group)}/chats/${ids.groupChat}/generate`, {
      speaker_id: ids.characterA, user_input: '风暴来了，谁去点灯？',
    }, { timeout: 120000 });
    assert(generated.status === 200, '群聊生成接口不是 200');
    const raw = typeof generated.data === 'string' ? generated.data : '';
    assert(!raw.includes('"type":"error"'), `群聊生成返回错误: ${raw.slice(0, 200)}`);
    assert(raw.includes('"type":"done"'), `群聊生成没有 done: ${raw.slice(0, 200)}`);
    const chat = await request('GET', `/api/groups/${encodeURIComponent(ids.group)}/chats/${ids.groupChat}`);
    assert(chat.data.messages.length >= 2, `群聊生成后消息数=${chat.data.messages.length}`);
    const last = chat.data.messages[chat.data.messages.length - 1];
    return `${last.name || last.speaker_id || 'speaker'}：${String(last.mes || '').slice(0, 40)}`;
  }, { optional: process.env.SMOKE_LLM === '0' });

  await step('小说项目保存/读取/搜索/删除', async () => {
    const draft = {
      title: `SmokeNovel${suffix}`,
      world: { book_name: `SmokeNovel${suffix}` },
      chapters: [{ title: '第一章 灯塔', summary: '岚舟点亮航道。' }],
      outline: ['灯塔', '风暴'],
    };
    const saved = await request('POST', '/api/creator/novel/projects', { draft, note: 'smoke' });
    ids.novel = saved.data.id;
    assert(ids.novel, '小说项目 id 为空');
    const loaded = await request('GET', `/api/creator/novel/projects/${encodeURIComponent(ids.novel)}`);
    assert(loaded.data.title === draft.title, '小说项目标题不对');
    const list = await request('GET', '/api/creator/novel/projects');
    assert(JSON.stringify(list.data).includes(ids.novel), '小说项目不在列表');
    const search = await request('GET', `/api/creator/novel/search?q=${encodeURIComponent('灯塔')}`);
    assert(search.status === 200, '小说搜索失败');
    return ids.novel;
  });

  await step('小说整本索引与全文检索', async () => {
    const chapterOne = `第一章 灯塔\n${'夜色压在栈桥上。'.repeat(20)}雪夜密道藏在灯塔地窖。`;
    const chapterTwo = `第二章 风暴\n${'浪头拍着旧码头。'.repeat(20)}守灯人敲响铜钟。`;
    const indexed = await request('POST', '/api/creator/novel/books/index', {
      title: `整本索引${suffix}`,
      novel: `${chapterOne}\n${chapterTwo}`,
    });
    assert(indexed.status === 200, `整本索引失败: ${indexed.status}`);
    const chapters = indexed.data.chapters || [];
    assert(chapters.length === 2, `拆章数量=${chapters.length}`);
    const first = chapters[0];
    const source = await request('GET', `/api/creator/novel/sources/${encodeURIComponent(first.source_hash)}`);
    assert(source.status === 200 && String(source.data.content || '').includes('雪夜密道'), '章节原文读取失败');
    const search = await request('GET', `/api/creator/novel/search?q=${encodeURIComponent('雪夜密道')}`);
    assert(search.status === 200, '整本检索失败');
    const hits = search.data.results || [];
    assert(hits.some((hit) => hit.source_hash === first.source_hash && hit.matched_in === '章节正文'), '全文检索未命中章节正文');
    return `${chapters.length} 章 / ${indexed.data.total_chars} 字`;
  });

  await step('备份创建/列表/删除', async () => {
    const created = await request('POST', '/api/backups', { label: 'smoke' }, { timeout: 60000 });
    ids.backup = created.data.backup?.id || created.data.id;
    assert(ids.backup, '备份 id 为空');
    const list = await request('GET', '/api/backups');
    assert(JSON.stringify(list.data).includes(ids.backup), '备份不在列表');
    await request('DELETE', `/api/backups/${encodeURIComponent(ids.backup)}`);
    return ids.backup;
  });

  await step('媒体生成（本地技能桥）', async () => {
    if (!localSkills) return '未传 --local-skills，跳过';
    const image = await request('POST', '/api/images/generate', { prompt: '风暴夜的北境灯塔，电影感', size: '64x64' }, { timeout: 60000 });
    assert(image.data.url?.endsWith('.png'), '图片 URL 不是 png');
    const imageBytes = await fetch(`${base}/${image.data.url}`, { signal: AbortSignal.timeout(10000) });
    const png = Buffer.from(await imageBytes.arrayBuffer());
    assert(png.subarray(0, 8).equals(Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a])), '图片不是 PNG');
    const tts = await request('POST', '/api/tts', { text: '风暴夜，灯塔仍然亮着。', format: 'mp3' }, { timeout: 60000 });
    assert(tts.data.mime === 'audio/wav', `TTS mime=${tts.data.mime}`);
    assert(tts.data.url?.endsWith('.wav'), `TTS URL 扩展名不是 wav: ${tts.data.url}`);
    const audioBytes = await fetch(`${base}/${tts.data.url}`, { signal: AbortSignal.timeout(10000) });
    const wav = Buffer.from(await audioBytes.arrayBuffer());
    assert(wav.subarray(0, 4).toString('ascii') === 'RIFF', 'TTS 不是 WAV');
    return `${png.length} bytes PNG + ${wav.length} bytes WAV`;
  });

  await step('离线语音合成与识别', async () => {
    if (!services.tts && !services.asr) return 'TTS/ASR 均未启用，跳过';
    let ttsBytes = 0;
    let wav = null;
    if (services.tts) {
      const tts = await request('POST', '/api/tts', { text: '你好，这是次元世界的语音链路测试。', format: 'wav' }, { timeout: 60000 });
      assert(tts.status === 200, `TTS HTTP ${tts.status}`);
      assert(tts.data.mime === 'audio/wav', `TTS mime=${tts.data.mime}`);
      const audio = await fetch(`${base}/${tts.data.url}`, { signal: AbortSignal.timeout(15000) });
      assert(audio.ok, `TTS 文件 HTTP ${audio.status}`);
      wav = Buffer.from(await audio.arrayBuffer());
      ttsBytes = wav.length;
      assert(wav.subarray(0, 4).toString('ascii') === 'RIFF', 'TTS 不是 WAV');
      voiceWav = wav;
    }
    let asrText = '';
    if (services.asr) {
      assert(wav, 'ASR 已启用但 TTS 未产出音频，无法验证识别');
      const asr = await request('POST', '/api/asr?language=Chinese', wav, {
        timeout: 120000,
        contentType: 'audio/wav',
      });
      assert(asr.status === 200, `ASR HTTP ${asr.status}: ${JSON.stringify(asr.data)}`);
      asrText = String(asr.data.text || '');
      assert(asrText.length > 0, 'ASR 文本为空');
    }
    return `tts=${ttsBytes} bytes，asr="${asrText}"`;
  });

  await step('流式 ASR WebSocket', async () => {
    if (!services.streaming_asr) return '未启用流式 ASR，跳过';
    assert(voiceWav, '没有可推流的 TTS WAV');
    const result = await streamAsr(voiceWav);
    assert(result.partials > 0, '流式 ASR 没有返回 partial');
    assert(result.final.length > 0, `流式 ASR 没有 final，events=${JSON.stringify(result.events.slice(-6))}`);
    return `partial=${result.partials}，final="${result.final}"`;
  });

  await step('Agent 新工具：翻译 / OCR / ASR / 图片编辑', async () => {
    if (!localSkills || baseUrl) return '未启动隔离本地技能实例，跳过';
    const mediaDir = path.join(agentWorkspace, 'smoke-media');
    fs.mkdirSync(mediaDir, { recursive: true });
    fs.writeFileSync(
      path.join(mediaDir, 'sample.png'),
      Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAusB9Y9ZQmcAAAAASUVORK5CYII=', 'base64'),
    );
    const wav = Buffer.alloc(4096);
    wav.write('RIFF', 0, 'ascii');
    wav.writeUInt32LE(4088, 4);
    wav.write('WAVEfmt ', 8, 'ascii');
    wav.writeUInt32LE(16, 16);
    wav.writeUInt16LE(1, 20);
    wav.writeUInt16LE(1, 22);
    wav.writeUInt32LE(16000, 24);
    wav.writeUInt32LE(32000, 28);
    wav.writeUInt16LE(2, 32);
    wav.writeUInt16LE(16, 34);
    wav.write('data', 36, 'ascii');
    wav.writeUInt32LE(4060, 40);
    fs.writeFileSync(path.join(mediaDir, 'sample.wav'), wav);

    const translate = await runAgentStream('调用 translate 工具，把文本 "The northern road is closed by snow." 翻译成简体中文。只调用一次工具，然后结束。');
    assert(translate.steps.some((item) => item.action?.type === 'tool' && item.action.name === 'translate'), 'translate 未被调用');
    assert(translate.status === 'completed', `translate 状态 ${translate.status}`);

    const ocr = await runAgentStream('调用 ocr.extract 工具，识别文件 smoke-media/sample.png 的文字。只调用一次工具，然后结束。');
    const ocrStep = ocr.steps.find((item) => item.action?.name === 'ocr.extract');
    assert(ocrStep?.observation?.text?.includes('测试 OCR 第一行'), `OCR 结果不对: ${JSON.stringify(ocrStep?.observation)}`);

    const asr = await runAgentStream('调用 asr.transcribe 工具，转写文件 smoke-media/sample.wav，language 用 Chinese。只调用一次工具，然后结束。');
    const asrStep = asr.steps.find((item) => item.action?.name === 'asr.transcribe');
    assert(asrStep?.observation?.text?.includes('本地语音识别测试'), `ASR 结果不对: ${JSON.stringify(asrStep?.observation)}`);

    const edit = await runAgentStream('调用 image.edit 工具，把 smoke-media/sample.png 改成水彩风格。只调用一次工具，然后结束。', { allowNetwork: true });
    const editStep = edit.steps.find((item) => item.action?.name === 'image.edit');
    assert(editStep?.observation?.bytes > 0, `图片编辑结果不对: ${JSON.stringify(editStep?.observation)}`);
    return `translate=${translate.status}，ocr=${ocrStep.observation.chars} 字，asr=${asrStep.observation.chars} 字，edit=${editStep.observation.bytes} bytes`;
  });

  await step('真实模型单聊生成', async () => {
    if (process.env.SMOKE_LLM === '0') return 'SMOKE_LLM=0，跳过';
    assert(ids.characterA, '角色创建失败，无法继续生成');
    const generated = await request('POST', '/api/generate', {
      character_id: ids.characterA, chat_id: ids.chat,
      user_input: '用一句话回应风声。', mode: 'normal',
    }, { timeout: 120000 });
    assert(generated.status === 200, '生成接口不是 200');
    let text = '';
    const raw = typeof generated.data === 'string' ? generated.data : '';
    if (generated.headers.get('content-type')?.includes('text/event-stream') || raw.includes('data:')) {
      const events = raw.split(/\r?\n/)
        .filter((line) => line.startsWith('data: '))
        .map((line) => {
          try { return JSON.parse(line.slice(6)); } catch { return null; }
        })
        .filter(Boolean);
      const done = events.findLast((event) => event.type === 'done');
      text = done?.text || events.filter((event) => event.type === 'delta').map((event) => event.text).join('');
      assert(!events.some((event) => event.type === 'error'), `生成流返回错误: ${JSON.stringify(events.find((event) => event.type === 'error'))}`);
    } else if (generated.data && typeof generated.data === 'object') {
      text = generated.data.text || generated.data.message || '';
    }
    assert(text && text.trim().length > 0, `模型返回为空（${raw.slice(0, 200)}）`);
    const chat = await request('GET', `/api/chats/${encodeURIComponent(ids.characterA)}/${ids.chat}`);
    assert(chat.data.messages.length >= 4, `生成后消息数=${chat.data.messages.length}`);
    return text.slice(0, 80);
  }, { optional: process.env.SMOKE_LLM === '0' });

  await step('Agent 真实只读运行', async () => {
    if (!withAgent) return '--with-agent 0，跳过';
    if (process.env.SMOKE_LLM === '0' || process.env.SMOKE_AGENT === '0') return 'SMOKE_LLM/SMOKE_AGENT=0，跳过';
    const run = await request('POST', '/api/agent/run', {
      goal: '只用 dice.roll 掷一颗六面骰，然后用一句话告诉我点数。不要调用任何写工具。',
      allow_write: false, allow_network: false, allow_process: false, allow_filesystem: false,
      max_steps: 3, profile: 'general',
    }, { timeout: 150000 });
    assert(run.data.id, 'Agent 运行没有 id');
    assert(['completed', 'failed', 'cancelled'].includes(run.data.status), `Agent 状态异常: ${run.data.status}`);
    assert(run.data.status === 'completed', `Agent 未完成: ${run.data.status} ${run.data.error || ''}`);
    const steps = run.data.steps || [];
    assert(steps.length >= 1, 'Agent 没有执行步骤');
    return `${run.data.id} / ${steps.length} steps / ${run.data.status}`;
  }, { optional: process.env.SMOKE_AGENT === '0' || process.env.SMOKE_LLM === '0' });

  // 清理：失败也不影响临时目录删除。
  await step('清理测试数据', async () => {
    const safeDelete = async (pathname) => {
      try { await request('DELETE', pathname); } catch { /* 已删除或不存在 */ }
    };
    if (ids.characterA) await safeDelete(`/api/chats/${encodeURIComponent(ids.characterA)}/${ids.chat + '-branch'}`);
    if (ids.characterA) await safeDelete(`/api/chats/${encodeURIComponent(ids.characterA)}/${ids.chat}`);
    if (ids.group) await safeDelete(`/api/groups/${encodeURIComponent(ids.group)}`);
    if (ids.world) await safeDelete(`/api/worlds/${encodeURIComponent(ids.world)}`);
    if (ids.preset) await safeDelete(`/api/presets/${encodeURIComponent(ids.preset)}`);
    if (ids.novel) await safeDelete(`/api/creator/novel/projects/${encodeURIComponent(ids.novel)}`);
    if (ids.characterA) await safeDelete(`/api/characters/${encodeURIComponent(ids.characterA)}`);
    if (ids.characterB) await safeDelete(`/api/characters/${encodeURIComponent(ids.characterB)}`);
    return '临时数据已清理';
  }, { optional: true });

  const report = {
    base,
    media: { localSkills: Boolean(localSkills), tts: Boolean(services.tts), asr: Boolean(services.asr), streamingAsr: Boolean(services.streaming_asr), image: Boolean(services.image) },
    expectedTools,
    passed: results.filter((item) => item.ok && !item.skipped).length,
    skipped: results.filter((item) => item.skipped).length,
    failed: failures,
    results,
  };
  fs.writeFileSync(path.join(process.cwd(), `smoke-report-${suffix}.json`), JSON.stringify(report, null, 2));
  log(`\nSMOKE_RESULT passed=${report.passed} skipped=${report.skipped} failed=${report.failed}`);
  return report.failed === 0 ? 0 : 1;
}

let exitCode = 1;
try {
  exitCode = await main();
} catch (error) {
  log(`SMOKE_FATAL ${error.stack || error}`);
  exitCode = 1;
} finally {
  if (child && child.exitCode === null) {
    child.kill('SIGTERM');
    await new Promise((resolve) => setTimeout(resolve, 500));
    if (child.exitCode === null) child.kill('SIGKILL');
  }
  if (tempDir) {
    try { fs.rmSync(tempDir, { recursive: true, force: true }); } catch { /* ignore */ }
  }
}
process.exit(exitCode);
