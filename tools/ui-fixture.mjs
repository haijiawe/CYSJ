// 生成一份固定的 UI 夹具：一个角色 + 一个带三条消息的会话。
// 浏览器冒烟和样式基线都靠它，保证每次跑的是同一屏。
//
//   node tools/ui-fixture.mjs <data-dir>
//
// 只写 characters/Lyra.json 和 chats/Lyra/default.jsonl，已存在就覆盖。

import { mkdirSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";

const root = process.argv[2];
if (!root) {
  console.error("用法: node tools/ui-fixture.mjs <data-dir>");
  process.exit(2);
}

const dir = resolve(root);
const card = {
  id: "Lyra",
  name: "Lyra",
  description: "夜雨里的信使。",
  personality: "话少、守时。",
  scenario: "旧城区的钟楼下。",
  first_mes: "你迟到了三分钟。",
  mes_example: "",
  creator_notes: "UI 夹具卡",
  system_prompt: "",
  post_history_instructions: "",
  alternate_greetings: ["雨还没停。"],
  group_only_greetings: [],
  regex_scripts: [],
  tags: ["测试", "信使"],
  creator: "troupe",
  character_version: "1.0",
  avatar: null,
  raw: {},
};

const message = (fields) => ({
  name: "User",
  is_user: true,
  is_system: false,
  send_date: "2026-11-28 21:00:00",
  mes: "",
  extra: {},
  swipes: [],
  swipe_id: 0,
  swipe_info: [],
  ...fields,
});

const header = {
  chat_metadata: { greeting_index: 0 },
  user_name: "User",
  character_name: "Lyra",
};
const messages = [
  message({ mes: "我来了。" }),
  message({
    name: "Lyra",
    is_user: false,
    send_date: "2026-11-28 21:00:05",
    mes: "你迟到了三分钟。",
    extra: { speaker_id: "Lyra" },
    swipes: ["你迟到了三分钟。"],
  }),
  message({ send_date: "2026-11-28 21:01:00", mes: "路上积水。" }),
];

mkdirSync(join(dir, "characters"), { recursive: true });
mkdirSync(join(dir, "chats", "Lyra"), { recursive: true });
writeFileSync(join(dir, "characters", "Lyra.json"), `${JSON.stringify(card, null, 2)}\n`, "utf8");
writeFileSync(
  join(dir, "chats", "Lyra", "default.jsonl"),
  [header, ...messages].map((row) => JSON.stringify(row)).join("\n") + "\n",
  "utf8",
);

// 群聊夹具：让后台的群定义、会话、记忆和导入导出有可点的真实数据。
const group = {
  id: "smoke-inn",
  name: "Smoke Inn",
  members: ["Lyra"],
  avatar: null,
  speaker_strategy: "manual",
  member_config: {},
  disabled_members: [],
  allow_self_responses: true,
  auto_mode_delay_ms: 0,
  generation_mode: "swap",
  generation_mode_join_prefix: "",
  generation_mode_join_suffix: "",
  fav: false,
  hide_muted_sprites: false,
  chat_id: "night",
  chats: ["night"],
  world_id: null,
  scene_name: "Smoke Inn",
  scenario: "雨夜，壁炉快灭了。",
  metadata: {},
};
const groupMessages = [
  message({ mes: "我推门进来。" }),
  message({
    name: "Lyra",
    is_user: false,
    send_date: "2026-11-28 21:02:05",
    mes: "门没关严，风把火吹歪了。",
    extra: { speaker_id: "Lyra" },
    swipes: ["门没关严，风把火吹歪了。"],
  }),
  message({ send_date: "2026-11-28 21:03:00", mes: "我把门关上了。" }),
  message({
    name: "Lyra",
    is_user: false,
    send_date: "2026-11-28 21:03:05",
    mes: "坐吧，雨还要下一阵。",
    extra: { speaker_id: "Lyra" },
    swipes: ["坐吧，雨还要下一阵。"],
  }),
  message({ send_date: "2026-11-28 21:04:00", mes: "你认识去北边的路吗？" }),
  message({
    name: "Lyra",
    is_user: false,
    send_date: "2026-11-28 21:04:05",
    mes: "认识，但今晚不走。",
    extra: { speaker_id: "Lyra" },
    swipes: ["认识，但今晚不走。"],
  }),
  message({ send_date: "2026-11-28 21:05:00", mes: "那明早呢？" }),
  message({
    name: "Lyra",
    is_user: false,
    send_date: "2026-11-28 21:05:05",
    mes: "明早看雪停不停。",
    extra: { speaker_id: "Lyra" },
    swipes: ["明早看雪停不停。"],
  }),
];
mkdirSync(join(dir, "groups"), { recursive: true });
mkdirSync(join(dir, "group_chats", "smoke-inn"), { recursive: true });
writeFileSync(join(dir, "groups", "smoke-inn.json"), `${JSON.stringify(group, null, 2)}\n`, "utf8");
writeFileSync(
  join(dir, "group_chats", "smoke-inn", "night.jsonl"),
  [header, ...groupMessages].map((row) => JSON.stringify(row)).join("\n") + "\n",
  "utf8",
);
console.log(`夹具已写入 ${dir}`);
