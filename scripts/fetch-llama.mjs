#!/usr/bin/env node
// Baixa o llama-server oficial (llama.cpp, MIT) fixado por versão + SHA-256 e coloca só o que ele
// precisa em src-tauri/resources/llama/, que o instalador embute no app.
//
// Uso: node scripts/fetch-llama.mjs [darwin-arm64|darwin-x64|linux-x64|win32-x64]
// (sem argumento: a plataforma desta máquina). Roda de novo só se a versão mudar.

import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const LLAMA_BUILD = "b12977"; // llama.cpp 1.1.1 — a mesma versão validada com o app
const ASSETS = {
  "darwin-arm64": { file: "macos-arm64.tar.gz", sha256: "3eca6041c3a4e1a42c56136c34b88c55f5dc52028b8947f3e688548de1d7b1c9" },
  "darwin-x64": { file: "macos-x64.tar.gz", sha256: "3c8fd1a9910907f13bb47481499222bad2ad47d23772347cb1c16663ace83a0f" },
  "linux-x64": { file: "ubuntu-x64.tar.gz", sha256: "59087e9af2e630a53bc41949c297b69a34d8c2b5aa6b60e1aa1fe11804d0a76b" },
  "win32-x64": { file: "win-cpu-x64.zip", sha256: "1c61e1b217253870cd32b1f8b066c8d9873776b30a3f26720f33468361dd78f8" },
};

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const outDir = path.join(root, "src-tauri", "resources", "llama");
const target = process.argv[2] ?? `${process.platform}-${process.arch}`;
const asset = ASSETS[target];
if (!asset) {
  console.error(`Plataforma sem llama-server fixado: ${target}. Opções: ${Object.keys(ASSETS).join(", ")}`);
  process.exit(1);
}
const isWindows = target.startsWith("win32");
const exe = isWindows ? "llama-server.exe" : "llama-server";
const stamp = `${LLAMA_BUILD} ${target} ${asset.sha256}`;
const stampFile = path.join(outDir, "VERSION");

if (fs.existsSync(path.join(outDir, exe)) && fs.readFileSync(stampFile, "utf8").trim() === stamp) {
  console.log(`[llama] ${LLAMA_BUILD} (${target}) já está em ${path.relative(root, outDir)}`);
  process.exit(0);
}

const name = `llama-${LLAMA_BUILD}-bin-${asset.file}`;
const url = `https://github.com/ggml-org/llama.cpp/releases/download/${LLAMA_BUILD}/${name}`;
// Arquivo baixado fica numa pasta nova e vazia, fora do repositório.
const work = fs.mkdtempSync(path.join(os.tmpdir(), "asmonux-assis-llama-"));
try {
  console.log(`[llama] baixando ${name}…`);
  const resp = await fetch(url);
  if (!resp.ok) throw new Error(`download falhou: HTTP ${resp.status}`);
  const data = Buffer.from(await resp.arrayBuffer());
  const digest = createHash("sha256").update(data).digest("hex");
  if (digest !== asset.sha256) throw new Error(`SHA-256 não confere (${digest}); arquivo descartado`);
  const archive = path.join(work, name);
  fs.writeFileSync(archive, data);

  const extracted = path.join(work, "x");
  fs.mkdirSync(extracted);
  // bsdtar (macOS, Windows 10+) abre .tar.gz e .zip.
  execFileSync("tar", ["-xf", archive, "-C", extracted]);
  const binDir = findDir(extracted, exe);
  if (!binDir) throw new Error(`${exe} não encontrado no pacote`);

  fs.rmSync(outDir, { recursive: true, force: true });
  fs.mkdirSync(outDir, { recursive: true });
  const files = target.startsWith("darwin") ? macClosure(binDir) : sharedLibs(binDir, exe);
  for (const file of files) {
    // Copia o conteúdo real com o nome que o binário procura: sem symlinks dentro do app.
    fs.copyFileSync(fs.realpathSync(path.join(binDir, file)), path.join(outDir, file));
    if (!isWindows) fs.chmodSync(path.join(outDir, file), 0o755);
  }
  const license = findFile(extracted, "LICENSE");
  if (license) fs.copyFileSync(license, path.join(outDir, "LICENSE-llama.cpp.txt"));
  fs.writeFileSync(stampFile, `${stamp}\n`);

  const total = files.reduce((n, f) => n + fs.statSync(path.join(outDir, f)).size, 0);
  console.log(`[llama] ${files.length} arquivos (${(total / 2 ** 20).toFixed(1)} MB) em ${path.relative(root, outDir)}`);
} finally {
  fs.rmSync(work, { recursive: true, force: true });
}

/** macOS: o llama-server e as dylibs que ele carrega (@rpath, recursivo), lidas com otool. */
function macClosure(dir) {
  const need = new Set();
  const todo = [exe];
  while (todo.length) {
    const file = todo.pop();
    if (need.has(file)) continue;
    need.add(file);
    const out = execFileSync("otool", ["-L", path.join(dir, file)], { encoding: "utf8" });
    for (const [, lib] of out.matchAll(/@rpath\/(\S+)/g)) if (!need.has(lib)) todo.push(lib);
  }
  return [...need].sort();
}

/** Linux/Windows: o executável e todas as bibliotecas compartilhadas do pacote. */
function sharedLibs(dir, exeName) {
  return fs
    .readdirSync(dir)
    .filter((f) => f === exeName || /\.(so(\.\d+)*|dll)$/i.test(f))
    .sort();
}

function findDir(dir, file) {
  if (fs.existsSync(path.join(dir, file))) return dir;
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    if (entry.isDirectory()) {
      const found = findDir(path.join(dir, entry.name), file);
      if (found) return found;
    }
  }
  return null;
}

function findFile(dir, file) {
  const found = findDir(dir, file);
  return found ? path.join(found, file) : null;
}
