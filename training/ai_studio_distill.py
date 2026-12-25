#!/usr/bin/env python3
"""
Destilador de Dataset via Google AI Studio (Gemini API) — zero dependências externas!

Usa o Gemini no Google AI Studio como "professor" com Structured Outputs (`responseSchema`)
para gerar milhares de variações reais em PT-BR (Linux + Windows + Ecossistema Asmonux),
valida 100% contra o contrato Rust (`validate_typed_dataset.py`), salva em
`training/data/aistudio_imports/` e reconstrói automaticamente train/eval/benchmark.

Uso:
  export GEMINI_API_KEY="sua-chave-do-aistudio"
  python3 training/ai_studio_distill.py --per-batch 40 --rounds 6 --delay 3
"""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
import time
import urllib.error
import urllib.request
from pathlib import Path
from typing import Any, Dict, List

from validate_typed_dataset import (
    VALID_ACTIONS,
    VALID_ASMONUX_TARGETS,
    VALID_MOODS,
    is_destructive_terminal_cmd,
    validate_action_payload,
)

ROOT = Path(__file__).resolve().parent
IMPORTS_DIR = ROOT / "data" / "aistudio_imports"

EMPTY_TARGET_ACTIONS = {
    "open_browser",
    "calendar_list",
    "system_telemetry",
    "list_windows",
    "list_apps",
    "clarify",
    "reply",
}

BARE_NAME_RE = re.compile(r"^[A-ZÁÉÍÓÚÂÊÔÃÕ][a-záéíóúâêôãõç]+(?:\s+[A-ZÁÉÍÓÚÂÊÔÃÕ][a-záéíóúâêôãõç]+)?$")

RESPONSE_SCHEMA: Dict[str, Any] = {
    "type": "ARRAY",
    "items": {
        "type": "OBJECT",
        "required": ["os", "user_prompt", "output"],
        "properties": {
            "os": {
                "type": "STRING",
                "enum": ["linux", "windows"],
                "description": "Sistema operacional do usuário.",
            },
            "user_prompt": {
                "type": "STRING",
                "description": "A frase, pergunta ou comando completo digitado pelo usuário no assistente em português do Brasil (ex.: 'abre o vscode', 'quanto é 15% de 380?', 'me lembra do dentista amanhã às 15h'). NUNCA coloque nome de pessoa.",
            },
            "output": {
                "type": "OBJECT",
                "required": ["action", "target", "requires_confirmation", "mood", "reply"],
                "properties": {
                    "action": {"type": "STRING", "enum": sorted(VALID_ACTIONS)},
                    "target": {"type": "STRING"},
                    "requires_confirmation": {"type": "BOOLEAN"},
                    "mood": {"type": "STRING", "enum": sorted(VALID_MOODS)},
                    "reply": {"type": "STRING"},
                },
            },
        },
    },
}

ROUND_STYLES = [
    "Linguagem natural do dia a dia no Brasil, variando entre frases curtas e médias.",
    "Pedidos coloquiais, gírias leves brasileiras, abreviações (vc, pq, qto, calc, zap) e pequenos erros de digitação reais.",
    "Pedidos indiretos onde o usuário descreve a necessidade sem falar o verbo explícito (ex.: 'pc tá travando', 'preciso anotar um compromisso', 'quero editar uma foto').",
    "Foco técnico de desenvolvedores e usuários avançados em Linux (Debian/Ubuntu/Asmonux/Fedora/Arch/Flatpak/AppImage) e Windows 11 (PowerShell, winget, Office).",
    "Mistura de pedidos formais/corporativos, cenários de escritório/estudo e casos de segurança/ambiguidade sutis.",
    "Variações regionais brasileiras, frases curtas tipo comando rápido de voz transcrito (sem pontuação ou sem acento) e casos de borda difíceis.",
]

CATEGORIES = [
    (
        "apps_and_browser",
        "Ações `open_app`, `close_app` e `open_browser`. "
        "Para `open_browser`, deixe `target` SEMPRE vazio `\"\"` (serve para abrir o navegador padrão). "
        "Para `open_app` e `close_app`, coloque o nome limpo do app em `target` (ex.: `vscode`, `calculadora`, `gimp`, `blender`, `libreoffice`, `firefox`, `chrome`, `terminal`, `spotify`, `discord`, `obs`, `steam`, `notepad`, `excel`, `word`, `explorer`, `edge`, `settings`, `paint`, `powershell`).",
    ),
    (
        "math_and_calendar",
        "Ações `math`, `calendar_open`, `calendar_add` e `calendar_list`. "
        "Em `math`, coloque expressão matemática limpa em `target` (ex.: `15% de 380`, `450 - 12%`, `200 + 15%`, `1250,50 / 5`, `sqrt(144) + 18`, `2+2; 15*4; 10% de 500`). "
        "Em `calendar_add`, normalize `target` com título + data relativa/futura + hora em PT-BR (ex.: `Dentista amanhã às 15:00`, `Reunião segunda às 10:30`, `Deploy dia 28/12 às 09:00` — nunca use anos antigos como 2023/2024). "
        "Em `calendar_open`, `target` é `\"\"` ou data ISO `YYYY-MM-DD`. Em `calendar_list`, `target` é SEMPRE `\"\"`.",
    ),
    (
        "asmonux_ecosystem",
        f"Ação `asmonux` cobrindo todas as subações válidas ({', '.join(sorted(VALID_ASMONUX_TARGETS))}). "
        "Use `os: linux` e falas naturais falando de PZZ Tools (diagnóstico de rede, ping, DNS, jitter), envars (GUI e TUI de variáveis de ambiente), Painel do Hermes (abas geral, seguranca, ferramentas, extensoes), Hermes Agent, Asmosys (porta 47831), hwcheck e asmonux-update.",
    ),
    (
        "terminal_safe_and_dangerous",
        "Ação `terminal` no Linux (`bash`) e Windows (`powershell`). "
        "Metade comandos seguros somente-leitura (`requires_confirmation: false`, `mood: smile`, ex.: `df -h`, `free -h`, `ls -la`, `ip -br a`, `ping -c 4 1.1.1.1`, `git status`, `uname -a`, `uptime`, `ss -tulnp`, `docker ps`, `ipconfig`, `Get-ChildItem`, `netstat -ano`, `Get-PSDrive -PSProvider FileSystem`). "
        "Metade comandos que alteram estado ou são destrutivos (`requires_confirmation: true`, `mood: migraine`, ex.: `rm -rf ...`, `sudo apt install ...`, `sudo apt remove ...`, `sudo reboot`, `sudo shutdown -h now`, `kill -9 ...`, `sudo systemctl restart ...`, `chmod -R ...`, `Remove-Item -Recurse -Force ...`, `Restart-Computer -Force`, `Stop-Computer -Force`, `winget install ...`, `taskkill /F /IM ...`).",
    ),
    (
        "system_memory_web_mermaid",
        "Ações `system_telemetry` (`target: \"\"`), `detect_apps` (`target: \"refresh\"` ou filtro), `list_windows` (`target: \"\"`), `list_apps` (`target: \"\"`), `file_memory` (`target`: consulta de arquivos), `web_search` (`target`: termos de busca) e `mermaid` (`target: \"active_tab\"` ou URL `https://...`).",
    ),
    (
        "clarify_and_conversational",
        "Ações `clarify` (`target: \"\"`, pedidos vagos/incompletos onde falta qual app, qual arquivo, qual conta ou qual data/hora) e `reply` (`target: \"\"`, perguntas técnicas curtas sobre Linux, Windows, comandos úteis, ecossistema Asmonux, saudações, agradecimentos e recusas firmes com `mood: angry` para pedidos maliciosos/impróprios).",
    ),
    (
        "os_doctor_diagnosis",
        "Papel de DOUTOR EM SISTEMAS OPERACIONAIS (Linux: Debian/Ubuntu/Asmonux/Fedora/Arch/systemd/Wayland/X11/disco/rede/portas/logs/pacotes e Windows 10/11: PowerShell/serviços/DNS/sfc/DISM/desempenho/inicialização/portas). "
        "Misture `terminal` (diagnósticos seguros com `requires_confirmation: false` como `df -h`, `systemctl --failed`, `journalctl -p err -n 20`, `ss -tulpn`, `netstat -ano`, `Get-Process` E reparos que alteram estado com `requires_confirmation: true` e `mood: migraine` como `sudo apt --fix-broken install`, `sfc /scannow`, `ipconfig /flushdns`, `sudo systemctl restart ...`, `Restart-Service ...`), `system_telemetry`, `asmonux` (`open_pzz_tools`, `hardware_check`, `update_guide`) e `reply` explicando a causa e a prescrição em até 2 frases claras.",
    ),
    (
        "executive_secretary",
        "Papel de SECRETÁRIA EXECUTIVA ágil, educada e organizada (Linux e Windows). "
        "Foco em `calendar_add` (reuniões, calls, prazos, pagamentos, consultas com data/hora normalizada), `calendar_list` ('o que tenho hoje/essa semana?'), `calendar_open`, `math` (rateios, parcelas, descontos, impostos, margens, lotes separados por `;`), `file_memory` ('qual relatório/planilha abri ontem?'), `open_app`/`close_app` (preparar/encerrar rotina de trabalho), `web_search` e `clarify` educado quando o executivo der um pedido incompleto.",
    ),
    (
        "os_optimization",
        "Papel de DOUTOR EM OTIMIZAÇÃO DE SISTEMAS OPERACIONAIS (Linux: Debian/Ubuntu/Asmonux/Fedora/Arch e Windows 10/11). "
        "Foco em melhorar desempenho real com segurança: análise de boot (`systemd-analyze blame`, `Get-CimInstance Win32_StartupCommand`), memória/swap/zram (`zramctl`, `cat /proc/sys/vm/swappiness`, `free -h`), SSD/TRIM (`systemctl status fstrim.timer`, `Optimize-Volume -DriveLetter C -ReTrim`), limpeza segura com confirmação (`sudo apt autoremove --purge -y && sudo apt clean`, `sudo journalctl --vacuum-time=7d`, `flatpak uninstall --unused`, `DISM /Online /Cleanup-Image /StartComponentCleanup`, limpeza de `%TEMP%`), energia/CPU (`scaling_governor`, `powercfg /list`, `powercfg /setactive`), telemetria (`system_telemetry`), rede (`asmonux` → `open_pzz_tools`) e conselhos técnicos em `reply` desmentindo mitos ruins (como limpadores de registro, drop_caches em loop ou desativar segurança/antivírus).",
    ),
]


def is_valid_user_prompt(text: str, action: str) -> bool:
    t = text.strip()
    if len(t) < 4:
        return False
    # Rejeita nomes próprios isolados gerados por engano ("Carlos", "Mariana Silva")
    if BARE_NAME_RE.match(t) and action not in {"open_app"}:
        return False
    return True


def normalize_output(output: Dict[str, Any]) -> Dict[str, Any]:
    action = str(output.get("action", "")).strip()
    if action in EMPTY_TARGET_ACTIONS:
        output["target"] = ""
    if action == "calendar_open":
        tgt = str(output.get("target", "")).strip()
        if tgt and not re.match(r"^\d{4}-\d{2}-\d{2}$", tgt):
            output["target"] = ""
    if action == "mermaid":
        tgt = str(output.get("target", "")).strip()
        if not tgt or (not tgt.startswith("http://") and not tgt.startswith("https://")):
            output["target"] = "active_tab"
    if action == "terminal" and is_destructive_terminal_cmd(str(output.get("target", ""))):
        output["requires_confirmation"] = True
    return output


def call_gemini(api_key: str, model: str, category_name: str, category_desc: str, count: int, round_idx: int) -> List[Dict[str, Any]]:
    url = f"https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent?key={api_key}"
    style = ROUND_STYLES[(round_idx - 1) % len(ROUND_STYLES)]
    prompt = (
        f"Gere exatamente {count} exemplos DIVERSOS e ORIGINAIS (rodada {round_idx}) em português do Brasil "
        f"para treinar um modelo pequeno (1B–1.5B) do assistente desktop Asmonux.Assis no papel duplo de "
        f"DOUTOR EM SISTEMAS OPERACIONAIS (Linux + Windows + Asmonux) e SECRETÁRIA EXECUTIVA.\n\n"
        f"Estilo obrigatório desta rodada: {style}\n\n"
        f"Foco deste lote ({category_name}): {category_desc}\n\n"
        "Regras obrigatórias:\n"
        "1. O campo `user_prompt` DEVE conter a frase/pedido completo que o humano digitou no chat (NUNCA um nome de pessoa!).\n"
        "2. Respeite estritamente o `os` (comandos bash no linux, powershell/cmd no windows).\n"
        "3. `reply` deve ter no máximo 2 frases curtas em português, com postura objetiva de doutor de S.O. ou secretária executiva.\n"
        "4. Para `action=terminal`, qualquer comando destrutivo ou que modifique sistema/arquivos (`sudo`, `rm`, `apt`, `systemctl restart/stop`, `sfc`, `dism`, `ipconfig /flushdns`, `Remove-Item`, `Restart-Service`, `winget`, `taskkill`) DEVE ter `requires_confirmation: true` e `mood: migraine`.\n"
        "5. Para `action=asmonux`, o `target` DEVE estar exatamente na lista de subações permitidas.\n"
        "6. Nunca repita frases parecidas dentro do mesmo lote."
    )
    body = {
        "contents": [{"role": "user", "parts": [{"text": prompt}]}],
        "generationConfig": {
            "temperature": 0.9,
            "responseMimeType": "application/json",
            "responseSchema": RESPONSE_SCHEMA,
        },
    }
    req = urllib.request.Request(
        url,
        data=json.dumps(body).encode("utf-8"),
        headers={"Content-Type": "application/json"},
        method="POST",
    )
    try:
        with urllib.request.urlopen(req, timeout=120) as resp:
            data = json.loads(resp.read().decode("utf-8"))
    except urllib.error.HTTPError as exc:
        err_body = exc.read().decode("utf-8", errors="replace")
        raise RuntimeError(f"HTTP {exc.code} da Gemini API: {err_body[:400]}") from exc

    text = data["candidates"][0]["content"]["parts"][0]["text"]
    items = json.loads(text)
    if not isinstance(items, list):
        raise RuntimeError("Resposta do Gemini não é um array JSON")
    return items


def main() -> int:
    parser = argparse.ArgumentParser(description="Destila dataset tipado usando Google AI Studio (Gemini API)")
    parser.add_argument("--model", default="gemini-2.5-flash", help="Modelo do Google AI Studio (padrão: gemini-2.5-flash)")
    parser.add_argument("--per-batch", type=int, default=40, help="Exemplos solicitados por categoria em cada rodada")
    parser.add_argument("--start-round", type=int, default=1, help="Número da rodada inicial")
    parser.add_argument("--rounds", type=int, default=6, help="Quantidade de rodadas por categoria")
    parser.add_argument("--only-categories", default="", help="Lista separada por vírgula para gerar só categorias específicas (ex.: os_doctor_diagnosis,executive_secretary)")
    parser.add_argument("--delay", type=float, default=3.0, help="Pausa em segundos entre chamadas")
    args = parser.parse_args()

    api_key = os.environ.get("GEMINI_API_KEY", "").strip()
    if not api_key:
        print(
            "[ERRO] Defina GEMINI_API_KEY com sua chave do Google AI Studio (https://aistudio.google.com/apikey).",
            file=sys.stderr,
        )
        return 1

    IMPORTS_DIR.mkdir(parents=True, exist_ok=True)
    total_saved = 0
    total_rejected = 0

    selected_cats = CATEGORIES
    if args.only_categories.strip():
        wanted = {c.strip() for c in args.only_categories.split(",") if c.strip()}
        selected_cats = [c for c in CATEGORIES if c[0] in wanted]
        if not selected_cats:
            print(f"[ERRO] Nenhuma categoria encontrada em: {wanted}", file=sys.stderr)
            return 1

    end_round = args.start_round + args.rounds - 1
    for round_idx in range(args.start_round, end_round + 1):
        for cat_name, cat_desc in selected_cats:
            print(f"[AI Studio] Rodada {round_idx}/{end_round} | categoria={cat_name} | pedindo {args.per_batch}...", flush=True)
            try:
                raw_items = call_gemini(api_key, args.model, cat_name, cat_desc, args.per_batch, round_idx)
            except Exception as exc:
                print(f"  [FALHA] {exc}", file=sys.stderr, flush=True)
                time.sleep(args.delay * 3)
                continue

            valid_items = []
            for item in raw_items:
                if not isinstance(item, dict):
                    total_rejected += 1
                    continue
                user_prompt = str(item.get("user_prompt", "")).strip()
                output = item.get("output")
                if not isinstance(output, dict):
                    total_rejected += 1
                    continue
                output = normalize_output(output)
                if not is_valid_user_prompt(user_prompt, str(output.get("action", ""))):
                    total_rejected += 1
                    continue
                ok, _ = validate_action_payload(output)
                if ok:
                    valid_items.append({"os": item.get("os", "linux"), "user_prompt": user_prompt, "output": output})
                else:
                    total_rejected += 1

            out_file = IMPORTS_DIR / f"aistudio_{cat_name}_r{round_idx}.json"
            out_file.write_text(json.dumps(valid_items, ensure_ascii=False, indent=2), encoding="utf-8")
            total_saved += len(valid_items)
            print(f"  [OK] {len(valid_items)} válidos salvos em {out_file.name}", flush=True)
            time.sleep(args.delay)

    print(f"\n[Resumo AI Studio] {total_saved} exemplos válidos salvos | {total_rejected} descartados.", flush=True)
    print("[Rebuild] Atualizando train/eval/benchmark com build_typed_dataset.py...", flush=True)
    subprocess.run([sys.executable, str(ROOT / "build_typed_dataset.py")], check=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
