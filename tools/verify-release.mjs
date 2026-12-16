#!/usr/bin/env node
// 常规发布门禁：真实编译 release 二进制，并跑隔离实例的端到端工作流冒烟。
//
// 用法：
//   node tools/verify-release.mjs
//   node tools/verify-release.mjs --skip-llm
//   node tools/verify-release.mjs --local-skills <技能根目录>
//
// 可用 CARGO_TARGET_DIR 指定独立目标目录（避免与别的构建争用 target/release）；
// 构建日志写入 <target>/release-build.log，不会修改真实数据目录。

import { spawn } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const args = process.argv.slice(2);
const skipLlm = args.includes('--skip-llm');
const forward = args.filter((arg) => arg !== '--skip-llm');
const binaryName = process.platform === 'win32' ? 'dimworld-cli.exe' : 'dimworld-cli';
const targetDir = process.env.CARGO_TARGET_DIR
  ? path.resolve(process.env.CARGO_TARGET_DIR)
  : path.join(repoRoot, 'target');
const binary = path.join(targetDir, 'release', binaryName);
const logFile = path.join(targetDir, 'release-build.log');

const startedAt = Date.now();
const beforeMtime = fs.existsSync(binary) ? fs.statSync(binary).mtimeMs : 0;
if (!process.env.CARGO_HOME && fs.existsSync('D:\\Dev\\cargo')) process.env.CARGO_HOME = 'D:\\Dev\\cargo';
if (!process.env.RUSTUP_HOME && fs.existsSync('D:\\Dev\\rustup')) process.env.RUSTUP_HOME = 'D:\\Dev\\rustup';

console.log('[release] cargo build --release --offline');
const logStream = fs.createWriteStream(logFile, { flags: 'w' });
const cargoCode = await new Promise((resolve, reject) => {
  const child = spawn('cargo', ['build', '--release', '--offline'], {
    cwd: repoRoot,
    shell: true,
    env: process.env,
    stdio: ['ignore', 'pipe', 'pipe'],
  });
  child.stdout.on('data', (chunk) => {
    logStream.write(chunk);
    if (process.env.VERIFY_RELEASE_VERBOSE === '1') process.stdout.write(chunk);
  });
  child.stderr.on('data', (chunk) => {
    logStream.write(chunk);
    if (process.env.VERIFY_RELEASE_VERBOSE === '1') process.stderr.write(chunk);
  });
  child.on('error', reject);
  child.on('exit', (code) => resolve(code ?? 1));
});
await new Promise((resolve) => logStream.end(resolve));

if (cargoCode !== 0) {
  console.error(`[release] 构建失败，退出码 ${cargoCode}，日志: ${logFile}`);
  process.exit(cargoCode);
}
if (!fs.existsSync(binary)) {
  console.error(`[release] 构建成功但找不到二进制: ${binary}`);
  process.exit(1);
}
const built = fs.statSync(binary);
if (built.mtimeMs < beforeMtime) {
  console.error(`[release] 二进制 mtime 早于构建前，疑似被替换成旧产物: ${binary}`);
  process.exit(1);
}
console.log(`[release] 二进制 ${binary} (${built.size} bytes, ${built.mtimeMs > beforeMtime ? '本次重链接' : '缓存命中且指纹最新'})`);

console.log('[release] node tools/smoke-workflows.mjs');
const smokeCode = await new Promise((resolve, reject) => {
  const child = spawn(process.execPath, ['tools/smoke-workflows.mjs', ...forward], {
    cwd: repoRoot,
    stdio: 'inherit',
    env: { ...process.env, DIMWORLD_EXE: binary, ...(skipLlm ? { SMOKE_LLM: '0' } : {}) },
  });
  child.on('error', reject);
  child.on('exit', (code) => resolve(code ?? 1));
});
if (smokeCode !== 0) {
  console.error(`[release] smoke-workflows 失败，退出码 ${smokeCode}`);
  process.exit(smokeCode);
}
console.log('[release] 通过：release 构建 + smoke-workflows');