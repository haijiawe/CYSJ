// 样式颜色预算（棘轮检查）。
//
// 背景：web/assets/*.css 里曾经有 1800+ 处字面色、800+ 种不同颜色，没有统一色彩层，
// 于是每个主题都得重抄一遍硬编码，浅色主题上出现「正文几乎看不见」这类问题。
// 这个脚本不要求一次性清理干净，只保证「不许再变多」：
//   - 每次改动后，字面色总量、去重色数、!important 数、字面文本色数都不能超过基线；
//   - 数量降下来了，用 --update 收紧基线，让它继续只减不增。
//
// 用法：
//   node tools/check-css-colors.mjs            # 检查
//   node tools/check-css-colors.mjs --update   # 按当前统计收紧基线
import { readFileSync, writeFileSync, readdirSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const cssDir = join(root, "web/assets");
const budgetPath = join(root, "tests/css-color-budget.json");

// 主题定义文件本来就要写色值，但仍计入总量；只是单独列出便于看趋势。
const THEME_FILES = new Set(["themes.css", "human.css", "anime.css", "deck.css"]);

const files = readdirSync(cssDir).filter((f) => f.endsWith(".css")).sort();

let hexOccurrences = 0;
let important = 0;
const distinct = new Set();
const literalTextColor = { total: 0, byFile: {} };

for (const name of files) {
  const text = readFileSync(join(cssDir, name), "utf8");
  const hexes = (text.match(/#[0-9a-fA-F]{3,8}\b/g) || []).map((h) => h.toLowerCase());
  hexOccurrences += hexes.length;
  for (const h of hexes) distinct.add(h);
  important += (text.match(/!important/g) || []).length;
  const literals = (text.match(/(?<!-)\bcolor:\s*#[0-9a-fA-F]{3,8}/g) || []).length;
  if (literals) {
    literalTextColor.byFile[name] = literals;
    literalTextColor.total += literals;
  }
}

const stats = {
  files: files.length,
  hex_occurrences: hexOccurrences,
  distinct_hex: distinct.size,
  important,
  literal_text_color: literalTextColor,
};

const update = process.argv.includes("--update");
const relBudget = "tests/css-color-budget.json";

if (update) {
  const body = {
    note: "样式颜色预算基线：只能往下调。改动样式后用 node tools/check-css-colors.mjs --update 收紧。",
    hex_occurrences: stats.hex_occurrences,
    distinct_hex: stats.distinct_hex,
    important: stats.important,
    literal_text_color: {
      total: stats.literal_text_color.total,
      byFile: stats.literal_text_color.byFile,
    },
  };
  writeFileSync(budgetPath, `${JSON.stringify(body, null, 2)}\n`, "utf8");
  console.log(`基线已更新：${relBudget}`);
  console.log(JSON.stringify(body, null, 2));
  process.exit(0);
}

const budget = JSON.parse(readFileSync(budgetPath, "utf8"));
const problems = [];

function compare(label, actual, limit, hint) {
  if (actual > limit) problems.push(`${label}: ${actual} > 预算 ${limit}${hint ? `（${hint}）` : ""}`);
}

compare("字面色总处数", stats.hex_occurrences, budget.hex_occurrences, "新样式请用 var(--t-*) 等令牌");
compare("去重色数", stats.distinct_hex, budget.distinct_hex, "同一个色差别再造新值");
compare("!important 处数", stats.important, budget.important, "优先调选择器权重，别叠 !important");
compare(
  "字面文本色 color:#",
  stats.literal_text_color.total,
  budget.literal_text_color.total,
  "组件文本色走 var(--t-*)，由主题覆盖"
);
for (const [name, count] of Object.entries(stats.literal_text_color.byFile)) {
  const limit = budget.literal_text_color.byFile?.[name] ?? 0;
  if (count > limit) problems.push(`${name} 字面文本色: ${count} > 预算 ${limit}`);
}
for (const name of Object.keys(budget.literal_text_color.byFile || {})) {
  if (!(name in stats.literal_text_color.byFile)) {
    problems.push(`${name} 已无字面文本色，基线可以收紧（node tools/check-css-colors.mjs --update）`);
  }
}

const summary = [
  `文件 ${stats.files}`,
  `字面色 ${stats.hex_occurrences}/${budget.hex_occurrences}`,
  `去重 ${stats.distinct_hex}/${budget.distinct_hex}`,
  `!important ${stats.important}/${budget.important}`,
  `字面文本色 ${stats.literal_text_color.total}/${budget.literal_text_color.total}`,
].join(" · ");

if (problems.length) {
  console.error(`样式颜色预算超了：\n  - ${problems.join("\n  - ")}`);
  console.error(summary);
  process.exit(1);
}

console.log(`ok  ${summary}`);
if (stats.hex_occurrences < budget.hex_occurrences || stats.distinct_hex < budget.distinct_hex) {
  console.log("提示：指标已低于基线，可运行 node tools/check-css-colors.mjs --update 收紧。");
}

// 未被任何 bundle 引用的样式文件：会悄悄腐烂，报出来但不拦。
// base.bundle.css 是把 app/tokens/stage/anime 手工拼起来再压缩的，
// 所以这里按「文件名是否出现在打包脚本里」判断，而不是只认 assets/x.css 路径。
const buildScript = readFileSync(join(root, "web/build-bundles.ps1"), "utf8");
const htmlFiles = readdirSync(join(root, "web")).filter((f) => f.endsWith(".html"));
const htmlText = htmlFiles.map((f) => readFileSync(join(root, "web", f), "utf8")).join("\n");
// 有的样式是运行时才插 <link>（如 admin.ts 动态加载 backstage.css），所以还要看脚本引用。
function readTs(dir) {
  let out = "";
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const full = join(dir, entry.name);
    if (entry.isDirectory()) out += readTs(full);
    else if (/\.(ts|mjs|js)$/.test(entry.name)) out += readFileSync(full, "utf8");
  }
  return out;
}
const scriptText = readTs(join(root, "web/assets"));
const orphans = files.filter(
  (f) => !buildScript.includes(f) && !htmlText.includes(f) && !scriptText.includes(f)
);
if (orphans.length) {
  console.log(`注意：这些样式没有进任何 bundle（未参与打包）：${orphans.join(", ")}`);
}

const themeNote = files.filter((f) => THEME_FILES.has(f));
if (themeNote.length) console.log(`主题定义文件（色值集中在这里是合理的）：${themeNote.join(", ")}`);