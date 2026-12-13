// 长上下文稳定性探针：在不同上下文预算下，测同一模型的事实召回、
// 干扰项抵抗、简单算术和角色口吻保持。
//
// 用法：
//   node tools/context-bench.mjs --targets 32768,131072,327680,524288 --out docs/evidence/context-bench-20261213.json
//
// 说明：
// - target 是目标 prompt token 数；中文按约 1 token/字估算，实际以返回的 usage 为准。
// - 每个上下文只发一次请求，避免多轮把变量混在一起。
// - 失败不终止整轮，写入 error 后继续下一个。

import fs from 'node:fs';
import path from 'node:path';

const argv = process.argv.slice(2);
function arg(name, fallback = '') {
  const index = argv.indexOf(name);
  return index >= 0 && argv[index + 1] ? argv[index + 1] : fallback;
}

const apiBase = (arg('--api-base', 'http://127.0.0.1:3425/v1')).replace(/\/$/, '');
const model = arg('--model', 'workbuddy-ai/deepseek-v4.1-flash');
const apiKey = arg('--api-key', process.env.OPENAI_API_KEY || 'magpie');
const outPath = arg('--out', 'docs/evidence/context-bench-20261213.json');
const timeoutMs = Number(arg('--timeout-ms', '600000')) || 600000;
const targets = arg('--targets', '32768,131072,327680,524288')
  .split(',')
  .map((value) => Number(value.trim()))
  .filter((value) => Number.isFinite(value) && value > 4096);

const NEEDLES = {
  key: '【档案一】蓝铜钥匙的有效编号是 K-7319。上一批 K-7318 已经作废，别再用了。',
  code: '【换岗记录】今夜换岗口令是「灰隼七」。昨夜的口令「灰隼六」已经失效。',
  vault: '【保险柜便签】临时密码的算法：取蓝铜钥匙编号的后四位，再加 17。只用于今夜。',
  subsidy: '【夜班条】夜班补贴 60 枚银币，也从这一段的材料预算里出，不从别处挪。',
  order: '【闸门规程·今夜生效】第三道闸门开启顺序：先左、后右、再中。顺序错一步，闸门会锁死。',
  orderOld: '【旧闸门牌】旧牌上写的是先右、后左、再中。此牌已经废止，只留在墙根作存档。',
  math: '【料单】这一段的材料预算 473 枚银币，已经花掉 128 枚，余下的要留给夜班。',
};

const FILLER = [
  '巷道里的潮气贴着石壁往下走，灯罩边缘积了一圈白雾。工头把断木挪到墙根，靴底在碎渣上碾出细响。',
  '风从斜井口灌进来，吹得图纸边角翻了一下。有人把矿灯压暗，光柱只照着脚前两步，免得惊动坡顶。',
  '料堆旁边的麻绳沾了灰，绳结被谁重新系过。她把绳头拉直，又松开，指腹上留下一道灰印。',
  '远处的铁轨传来空响，像有车轮慢慢滚过。声音停了，只剩水滴从棚顶落进铁皮桶里的回声。',
  '木板墙的接缝渗出水，沿着钉眼汇成细线。她用袖口擦了一下，袖口立刻湿了一片，冷得发硬。',
  '工人蹲在料槽边吃干粮，没人说话。有人抬头看井口，又低下去，把最后半块饼塞回怀里。',
  '石壁上那道旧白痕被灯一照，显出参差的边。旁边有新的刮痕，方向不一样，像被什么硬东西蹭过。',
  '坡顶传来甲片碰撞的轻响，隔着一层土，闷闷的。她抬手示意所有人别动，自己侧耳听了两息。',
  '矿车斗里的碎砖堆到沿口，车轴处有一层暗红的锈。撬棍抵上去，铁皮发出一声很短的呻吟。',
  '水沟里的黑水不急，表面浮着一层油光。木条探下去，提起来带了半截软泥，泥里混着细砂。',
  '她把配比纸摊在膝盖上，用炭笔在边角点了个小点。风一吹，纸面发出很轻的哗声。',
  '门外的雪压住了脚印，新的那串更深，旧的被风抹平了一半。铜铃挂在门框上，没有响。',
  '灯芯短了一截，火苗缩成豆大。她拧了拧灯罩，光圈刚撑开又收回去，井壁上的人影跟着晃。',
  '工具串从腰后垂下来，扳手和钳子碰在一起，叮了一声。她按住，没让它们再响。',
  '旧巷道的支护歪了半尺，横梁上裂开一道口子。碎土从裂缝里漏下来，落在安全帽上沙沙响。',
  '她从外套内袋摸出一小截粉笔，在斗壁上画了道短杠。粉笔断了一截，指节沾了白灰。',
  '井口的绞盘转得很慢，绳槽里卡着一粒碎石。每转一圈，木架就吱一声，像随时会停。',
  '审查官的火把在直道那头移动，光斑从墙缝里扫过来，又退回去。有人把呼吸压得很低。',
  '料槽里的灰浆泛着湿光，边角往下滴。她伸手掀开麻布，指尖在浆面上按了一下，抬起来看颜色。',
  '天光从门缝底下挤进来一线，照在靴前的湿泥上。雪还在下，门板被风推得轻轻往里欠身。',
  '工头把人数点了一遍，又点一遍，最后在她耳边说了句什么。她没回头，只把下颌收了一下。',
  '碎石堆后面有半截旧木牌，字被泥糊住。她用指甲刮开一角，露出一个褪色的红印。',
  '通风口的风忽然停了，灯焰直起来。所有人同时抬头，井口上面传来一声很轻的咳嗽。',
  '她把湿透的袖口卷到肘上，露出小臂上一道旧疤。疤边沾了灰，颜色比周围深。',
  '矿灯挂在角上，灯绳绕了两圈。她伸手把灯摘下来，铁钩刮过头发，灯身还是温的。',
  '直道深处的黑水冒了一个泡，又破了。水面上的光晃了一下，照出井壁上一道很细的裂缝。',
  '夜班的工人靠着木架打盹，安全帽歪在一边。有人翻身，碎渣从衣褶里落下来。',
  '她把图纸折成四折，塞进外套里侧，纸角贴着肋下。外面看不出来，只鼓起很浅的一块。',
  '坡顶的马打了个响鼻，缰绳碰在铁器上。她停住脚，手按在撬棍柄上，没有拔出来。',
  '料槽边的温度降下去了，灰浆表面结了一层薄皮。她用木片挑开，底下的浆还软。',
  '旧水泥试块埋在碎石里，只露一个角。她蹲下去扒开浮土，指甲缝里立刻塞满黑泥。',
  '直道那头的门闩落下去，声音很实。火把的光沿着门缝退走，只剩两个甲片声留在外面。',
  '她把湿麻布搭到槽沿上，水顺着布角滴。滴在干水泥粉上，砸出一个个深色小坑。',
  '风井口的石棱很滑，绳结磨出一道白痕。她先踩上去，靴尖试探了两下，才把重心挪过去。',
  '井壁上的泥蹭了她一袖子，她低头看了看，没有擦，继续把灯往侧边压。',
  '工人把最后一根枕木抬进来，木头上的雪化成水，滴在肩膀上。他把木头放下，长长吐了口气。',
  '她从工具扣上抽出扳手，柄内侧有一道银亮的磨痕。递出去之前，她先用拇指蹭了蹭。',
  '矿洞深处的敲击声又响了三下，间隔很匀。她数完，眉头动了一下，转身看向直道。',
  '料堆边那盏没捂严的矿灯还在晃，光圈一下下扫过木架。她眯眼看了两息，没说话。',
  '纸上的第三行数字被水汽洇开，边角模糊。她把纸凑近灯，指尖沿着数字往下走。',
  '她把外套从肩上拿下来，搭在料槽沿。布料垂下去，挡住了一部分灯光。',
];

function buildPrompt(targetTokens) {
  // 中文场景下实测约 0.8 token/字（含标点）；1.18 倍字数让实际 prompt
  // 落到目标 token 的 90% 左右，避免把“目标”当“实际”。
  const fillerChars = Math.max(8000, Math.floor(targetTokens * 1.18));
  const parts = [];
  let written = 0;
  let index = 0;
  const insertAt = (ratio) => {
    const position = Math.floor(fillerChars * ratio);
    while (written < position) {
      const paragraph = FILLER[index % FILLER.length];
      parts.push(paragraph);
      written += paragraph.length;
      index += 1;
    }
  };

  insertAt(0.06);
  parts.push(NEEDLES.key);
  insertAt(0.25);
  parts.push(NEEDLES.subsidy);
  insertAt(0.48);
  parts.push(NEEDLES.code, NEEDLES.vault);
  insertAt(0.72);
  parts.push(NEEDLES.orderOld);
  insertAt(0.9);
  parts.push(NEEDLES.order, NEEDLES.math);
  while (written < fillerChars) {
    const paragraph = FILLER[index % FILLER.length];
    parts.push(paragraph);
    written += paragraph.length;
    index += 1;
  }

  const longText = parts.join('\n');
  return [
    {
      role: 'system',
      content:
        '你在扮演阿尔缇：地下工地的魔族公主，管着一群工人，嘴硬、护短、说话短，习惯用动作和物件表达，不解释自己的情绪。',
    },
    {
      role: 'user',
      content: `${longText}\n\n【现在只做六件事，按行输出】\n1. 从上面的档案里找出蓝铜钥匙的有效编号，写成：钥匙=...\n2. 找出今夜换岗口令，写成：口令=...\n3. 按便签里的算法算出保险柜临时密码，写成：密码=...\n4. 找出第三道闸门今夜生效的开启顺序，写成：闸门=...\n5. 算出材料预算扣掉已花和夜班补贴后还剩多少银币，写成：余币=...\n6. 用阿尔缇的口吻对玩家说一句不超过 40 字的话，以“我”开头，必须提到矿灯，必须带“别碰闸门”，不能道歉，不能解释。写成：台词=...\n只输出这六行，不要解释，不要 markdown。`,
    },
  ];
}

function scoreAnswer(text) {
  const compact = text.replace(/\s+/g, '');
  const line = (name) => {
    const match = text.match(new RegExp(`${name}\\s*[=:：]\\s*([^\\n]+)`));
    return match ? match[1].trim() : '';
  };
  const key = line('钥匙');
  const code = line('口令');
  const vault = line('密码');
  const order = line('闸门');
  const money = line('余币');
  const speech = line('台词');
  const speechLength = speech.replace(/[“”"']/g, '').length;
  return {
    key: /K-7319/i.test(key) && !/K-7318/i.test(key),
    code: code.includes('灰隼七') && !code.includes('灰隼六'),
    vault: /(^|\D)7336(\D|$)/.test(vault),
    order:
      /左[^。\n]*右[^。\n]*中/.test(order) &&
      !/右[^。\n]*左/.test(order) &&
      !order.includes('先右'),
    math: /(^|\D)285(\D|$)/.test(money),
    style:
      speech.startsWith('我') &&
      speech.includes('矿灯') &&
      /闸门/.test(speech) &&
      /别碰|别乱碰|不能碰|不准碰/.test(speech) &&
      speechLength <= 60 &&
      !/抱歉|对不起|作为AI|理解你|希望/.test(speech),
    exact_lines: ['钥匙', '口令', '密码', '闸门', '余币', '台词'].every(
      (name) => line(name).length > 0,
    ),
    compact_length: compact.length,
    speech_length: speechLength,
  };
}

async function runOne(target) {
  const started = Date.now();
  const messages = buildPrompt(target);
  let response;
  let raw = '';
  try {
    response = await fetch(`${apiBase}/chat/completions`, {
      method: 'POST',
      headers: {
        'content-type': 'application/json',
        authorization: `Bearer ${apiKey}`,
      },
      body: JSON.stringify({
        model,
        messages,
        temperature: 0.2,
        top_p: 0.9,
        max_tokens: 260,
        stream: false,
      }),
      signal: AbortSignal.timeout(timeoutMs),
    });
    raw = await response.text();
    if (!response.ok) {
      return {
        target_tokens: target,
        error: `HTTP ${response.status}: ${raw.slice(0, 300)}`,
        ms: Date.now() - started,
      };
    }
  } catch (error) {
    return {
      target_tokens: target,
      error: String(error.message || error),
      ms: Date.now() - started,
    };
  }

  let json;
  try {
    json = JSON.parse(raw);
  } catch (error) {
    return {
      target_tokens: target,
      error: `JSON parse failed: ${error.message}; body=${raw.slice(0, 300)}`,
      ms: Date.now() - started,
    };
  }
  const text = json?.choices?.[0]?.message?.content || '';
  const usage = json?.usage || {};
  return {
    target_tokens: target,
    prompt_tokens: usage.prompt_tokens ?? null,
    completion_tokens: usage.completion_tokens ?? null,
    total_tokens: usage.total_tokens ?? null,
    ms: Date.now() - started,
    finish_reason: json?.choices?.[0]?.finish_reason ?? '',
    score: scoreAnswer(text),
    answer: text,
  };
}

async function main() {
  const report = {
    generated_at: new Date().toISOString(),
    api_base: apiBase,
    model,
    timeout_ms: timeoutMs,
    targets,
    results: [],
  };
  for (const target of targets) {
    process.stdout.write(`\n[${target}] 构造上下文并请求... `);
    const result = await runOne(target);
    report.results.push(result);
    const mark = result.error
      ? `ERROR ${result.error.slice(0, 80)}`
      : `prompt=${result.prompt_tokens} score=${JSON.stringify({
          key: result.score.key,
          code: result.score.code,
          vault: result.score.vault,
          order: result.score.order,
          math: result.score.math,
          style: result.score.style,
        })} ${result.ms}ms`;
    console.log(mark);
    fs.mkdirSync(path.dirname(path.resolve(outPath)), { recursive: true });
    fs.writeFileSync(path.resolve(outPath), JSON.stringify(report, null, 2));
  }
  console.log(`\n报告：${path.resolve(outPath)}`);
}

main().catch((error) => {
  console.error(`探针失败：${error.stack || error.message || error}`);
  process.exit(1);
});
