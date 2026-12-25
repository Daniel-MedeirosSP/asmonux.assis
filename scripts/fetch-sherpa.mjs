#!/usr/bin/env node
// Baixa o sherpa-onnx oficial (k2-fsa, Apache-2.0; ONNX Runtime da Microsoft, MIT) fixado por versão
// + SHA-256 e coloca só o necessário para o `sherpa-onnx-offline` em src-tauri/resources/sherpa/,
// que o instalador embute no app. É o motor que roda o modelo de voz Parakeet TDT.
//
// Uso: node scripts/fetch-sherpa.mjs [darwin-arm64|darwin-x64|linux-x64|win32-x64]
// (sem argumento: a plataforma desta máquina). Roda de novo só se a versão mudar.

import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const SHERPA_VERSION = "v2.0.4";
const ASSETS = {
  "darwin-arm64": { file: "osx-arm64-shared", sha256: "c90764fa60b1a9df34e67e2770a41d1f55e7e412c0f8a38cf43415b5ab8e028e" },
  "darwin-x64": { file: "osx-x64-shared", sha256: "c4b5c47486516affccd26200e14dd0c4553fee1e8239bce901dac4e9948d7bf5" },
  "linux-x64": { file: "linux-x64-shared", sha256: "941e4d2617bd6cc7a57c0b5db13d1066cecaf1972c500e885bbfd754d441f4d0" },
  "win32-x64": { file: "win-x64-shared-MT-Release", sha256: "111d4a471e049b65137bef589837f4fdcab4d4732cc4e4a7f2412f16063d41bc" },
};
// Licenças que precisam ir junto com os binários.
const LICENSES = [
  {
    out: "LICENSE-sherpa-onnx.txt",
    url: `https://raw.githubusercontent.com/k2-fsa/sherpa-onnx/${SHERPA_VERSION}/LICENSE`,
    sha256: "cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30",
  },
  {
    out: "LICENSE-onnxruntime.txt",
    url: "https://raw.githubusercontent.com/microsoft/onnxruntime/v1.28.2/LICENSE",
    sha256: "2f07c72751aed99790b8a4869cf2311df85a860b22ded05fa22803587a48922c",
  },
];

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const outDir = path.join(root, "src-tauri", "resources", "sherpa");
const target = process.argv[2] ?? `${process.platform}-${process.arch}`;
const asset = ASSETS[target];
if (!asset) {
  console.error(`Plataforma sem sherpa-onnx fixado: ${target}. Opções: ${Object.keys(ASSETS).join(", ")}`);
  process.exit(1);
}
const isWindows = target.startsWith("win32");
const exe = isWindows ? "sherpa-onnx-offline.exe" : "sherpa-onnx-offline";
const stamp = `${SHERPA_VERSION} ${target} ${asset.sha256}`;
const stampFile = path.join(outDir, "VERSION");

if (fs.existsSync(path.join(outDir, "bin", exe)) && fs.readFileSync(stampFile, "utf8").trim() === stamp) {
  console.log(`[sherpa] ${SHERPA_VERSION} (${target}) já está em ${path.relative(root, outDir)}`);
  process.exit(0);
}

const name = `sherpa-onnx-${SHERPA_VERSION}-${asset.file}.tar.bz2`;
const url = `https://github.com/k2-fsa/sherpa-onnx/releases/download/${SHERPA_VERSION}/${name}`;
// Arquivo baixado fica numa pasta nova e vazia, fora do repositório.
const work = fs.mkdtempSync(path.join(os.tmpdir(), "asmonux-assis-sherpa-"));
try {
  console.log(`[sherpa] baixando ${name}…`);
  const archive = path.join(work, name);
  fs.writeFileSync(archive, await download(url, asset.sha256));

  const extracted = path.join(work, "x");
  fs.mkdirSync(extracted);
  execFileSync("tar", ["-xf", archive, "-C", extracted]);
  const pkg = findDir(extracted, "bin");
  if (!pkg || !fs.existsSync(path.join(pkg, "bin", exe))) throw new Error(`${exe} não encontrado no pacote`);

  fs.rmSync(outDir, { recursive: true, force: true });
  const files = target.startsWith("darwin") ? macClosure(pkg) : sharedLibs(pkg);
  for (const rel of files) {
    const dest = path.join(outDir, rel);
    fs.mkdirSync(path.dirname(dest), { recursive: true });
    // Conteúdo real com o nome que o binário procura: sem symlinks dentro do app.
    fs.copyFileSync(fs.realpathSync(path.join(pkg, rel)), dest);
    if (!isWindows) fs.chmodSync(dest, 0o755);
  }
  for (const lic of LICENSES) fs.writeFileSync(path.join(outDir, lic.out), await download(lic.url, lic.sha256));
  fs.writeFileSync(stampFile, `${stamp}\n`);

  const total = files.reduce((n, f) => n + fs.statSync(path.join(outDir, f)).size, 0);
  console.log(`[sherpa] ${files.length} arquivos (${(total / 2 ** 20).toFixed(1)} MB) em ${path.relative(root, outDir)}`);
} finally {
  fs.rmSync(work, { recursive: true, force: true });
}

async function download(fileUrl, sha256) {
  const resp = await fetch(fileUrl);
  if (!resp.ok) throw new Error(`download de ${fileUrl} falhou: HTTP ${resp.status}`);
  const data = Buffer.from(await resp.arrayBuffer());
  const digest = createHash("sha256").update(data).digest("hex");
  if (digest !== sha256) throw new Error(`SHA-256 de ${fileUrl} não confere (${digest}); arquivo descartado`);
  return data;
}

/** macOS: bin/sherpa-onnx-offline e as dylibs @rpath que ele carrega (procuradas em bin/ e lib/). */
function macClosure(pkg) {
  const need = new Set();
  const todo = [path.join("bin", exe)];
  while (todo.length) {
    const rel = todo.pop();
    if (need.has(rel)) continue;
    need.add(rel);
    const out = execFileSync("otool", ["-L", path.join(pkg, rel)], { encoding: "utf8" });
    for (const [, lib] of out.matchAll(/@rpath\/(\S+)/g)) {
      const found = ["lib", "bin"].map((d) => path.join(d, lib)).find((r) => fs.existsSync(path.join(pkg, r)));
      if (found && !need.has(found)) todo.push(found);
    }
  }
  return [...need].sort();
}

/** Linux/Windows: o executável e as bibliotecas compartilhadas do pacote (bin/ e lib/). */
function sharedLibs(pkg) {
  const out = [path.join("bin", exe)];
  for (const dir of ["bin", "lib"]) {
    const full = path.join(pkg, dir);
    if (!fs.existsSync(full)) continue;
    for (const f of fs.readdirSync(full)) {
      if (/\.(so(\.\d+)*|dll)$/i.test(f)) out.push(path.join(dir, f));
    }
  }
  return [...new Set(out)].sort();
}

function findDir(dir, sub) {
  if (fs.existsSync(path.join(dir, sub)) && fs.statSync(path.join(dir, sub)).isDirectory()) return dir;
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    if (entry.isDirectory()) {
      const found = findDir(path.join(dir, entry.name), sub);
      if (found) return found;
    }
  }
  return null;
}
