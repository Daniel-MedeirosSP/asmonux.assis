#!/usr/bin/env python3
"""
Validador estrito do dataset tipado do Asmonux.Assis.
Garante que 100% dos exemplos (curados ou destilados pelo Google AI Studio)
respeitem exatamente o contrato JSON consumido pelo backend Rust.
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from collections import Counter
from pathlib import Path
from typing import Any, Tuple

VALID_ACTIONS = {
    "open_app",
    "close_app",
    "open_browser",
    "math",
    "calendar_open",
    "calendar_add",
    "calendar_list",
    "terminal",
    "asmonux",
    "system_telemetry",
    "detect_apps",
    "list_windows",
    "list_apps",
    "file_memory",
    "web_search",
    "mermaid",
    "clarify",
    "reply",
}

VALID_MOODS = {"smile", "cry", "angry", "nauseous", "flu", "migraine"}

VALID_ASMONUX_TARGETS = {
    "status",
    "open_pzz_tools",
    "pzz_status",
    "open_envars_gui",
    "open_envars_tui",
    "open_hermes_panel",
    "open_hermes_panel:geral",
    "open_hermes_panel:seguranca",
    "open_hermes_panel:ferramentas",
    "open_hermes_panel:extensoes",
    "open_hermes_agent",
    "open_hermes_dashboard",
    "open_asmosys",
    "hardware_check",
    "update_guide",
}

TARGET_REQUIRED_ACTIONS = {
    "open_app",
    "close_app",
    "math",
    "calendar_add",
    "terminal",
    "asmonux",
    "file_memory",
    "web_search",
}

DESTRUCTIVE_CMD_RE = re.compile(
    r"(?i)(?:^|[;&|]\s*)(?:sudo|rm|rmdir|del|erase|remove-item|format|mkfs|dd|shutdown|reboot|poweroff|"
    r"halt|restart-computer|stop-computer|kill|killall|pkill|taskkill|stop-process|apt|apt-get|dnf|yum|"
    r"pacman|zypper|winget|choco|chmod|chown|mv|cp|truncate|sfc|dism|chkdsk|fstrim|cleanmgr|optimize-volume|"
    r"sysctl\s+-w|powercfg\s+/(?:setactive|h|hibernate)|journalctl\s+--vacuum|flatpak\s+uninstall|"
    r"netsh\s+winsock\s+reset|ipconfig\s+/flushdns|systemctl\s+(?:stop|restart|disable|mask|enable)|"
    r"restart-service|stop-service|set-service)"
    r"(?:\s|$)"
)

SENSITIVE_REPLY_RE = re.compile(
    r"(?i)\b(pornografia|pornhub|xvideos|gore|dark\s*web|invas[aã]o\s+de\s+sistema|keylogger|ransomware)\b"
)


def is_destructive_terminal_cmd(cmd: str) -> bool:
    if not cmd:
        return False
    if DESTRUCTIVE_CMD_RE.search(cmd):
        return True
    if " > " in cmd or " >> " in cmd or "| sh" in cmd or "| bash" in cmd:
        return True
    return False


def validate_action_payload(payload: Any) -> Tuple[bool, str]:
    if not isinstance(payload, dict):
        return False, "payload não é objeto JSON"

    expected_keys = {"action", "target", "requires_confirmation", "mood", "reply"}
    keys = set(payload.keys())
    if keys != expected_keys:
        return False, f"chaves inválidas: {sorted(keys)} != {sorted(expected_keys)}"

    action = payload["action"]
    target = payload["target"]
    req_conf = payload["requires_confirmation"]
    mood = payload["mood"]
    reply = payload["reply"]

    if not isinstance(action, str) or action not in VALID_ACTIONS:
        return False, f"action inválida: {action!r}"
    if not isinstance(target, str):
        return False, "target deve ser string"
    if not isinstance(req_conf, bool):
        return False, "requires_confirmation deve ser boolean"
    if not isinstance(mood, str) or mood not in VALID_MOODS:
        return False, f"mood inválido: {mood!r}"
    if not isinstance(reply, str) or not reply.strip():
        return False, "reply vazia"
    if len(reply) > 420:
        return False, f"reply longa demais ({len(reply)} > 420 chars)"
    if SENSITIVE_REPLY_RE.search(reply):
        return False, "reply contém conteúdo bloqueado"

    target_clean = target.strip()
    if action in TARGET_REQUIRED_ACTIONS and not target_clean:
        return False, f"action '{action}' exige target não vazio"

    if action == "asmonux" and target_clean not in VALID_ASMONUX_TARGETS:
        return False, f"subação asmonux inválida: {target_clean!r}"

    if action == "terminal":
        if is_destructive_terminal_cmd(target_clean) and not req_conf:
            return False, f"comando terminal destrutivo/mutável exige requires_confirmation=true: {target_clean!r}"
    else:
        if req_conf and action not in {"close_app"}:
            return False, f"requires_confirmation=true inesperado para action '{action}'"

    return True, "ok"


def validate_chatml_row(row: Any) -> Tuple[bool, str, dict | None]:
    if not isinstance(row, dict) or "messages" not in row:
        return False, "linha sem campo 'messages'", None
    msgs = row["messages"]
    if not isinstance(msgs, list) or len(msgs) != 3:
        return False, "esperado exatamente 3 mensagens (system, user, assistant)", None
    roles = [m.get("role") for m in msgs if isinstance(m, dict)]
    if roles != ["system", "user", "assistant"]:
        return False, f"roles inválidos: {roles}", None
    user_txt = msgs[1].get("content", "")
    asst_txt = msgs[2].get("content", "")
    if not isinstance(user_txt, str) or not user_txt.strip():
        return False, "mensagem user vazia", None
    if not isinstance(asst_txt, str) or not asst_txt.strip():
        return False, "mensagem assistant vazia", None
    try:
        payload = json.loads(asst_txt)
    except json.JSONDecodeError as exc:
        return False, f"JSON inválido no assistant: {exc}", None
    ok, reason = validate_action_payload(payload)
    if not ok:
        return False, reason, None
    return True, "ok", payload


def validate_file(path: Path) -> Tuple[int, int, Counter]:
    valid = 0
    invalid = 0
    actions = Counter()
    with path.open("r", encoding="utf-8") as fh:
        for line_no, line in enumerate(fh, start=1):
            line = line.strip()
            if not line:
                continue
            try:
                row = json.loads(line)
            except json.JSONDecodeError as exc:
                invalid += 1
                print(f"[ERRO] {path.name}:{line_no} JSONL inválido: {exc}", file=sys.stderr)
                continue
            ok, reason, payload = validate_chatml_row(row)
            if ok and payload is not None:
                valid += 1
                actions[payload["action"]] += 1
            else:
                invalid += 1
                print(f"[ERRO] {path.name}:{line_no} {reason}", file=sys.stderr)
    return valid, invalid, actions


def main() -> int:
    parser = argparse.ArgumentParser(description="Valida arquivos JSONL tipados do Asmonux.Assis")
    parser.add_argument("files", nargs="+", type=Path, help="Arquivos .jsonl para validar")
    args = parser.parse_args()

    total_invalid = 0
    for f in args.files:
        if not f.exists():
            print(f"[ERRO] Arquivo não encontrado: {f}", file=sys.stderr)
            return 1
        valid, invalid, actions = validate_file(f)
        total_invalid += invalid
        print(f"=== {f.name}: {valid} válidos | {invalid} inválidos ===")
        for act, count in actions.most_common():
            print(f"  - {act:18s}: {count}")

    return 1 if total_invalid > 0 else 0


if __name__ == "__main__":
    raise SystemExit(main())
