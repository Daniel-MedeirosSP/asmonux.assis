# Guia Rápido: Gerar Dataset Tipado no Google AI Studio (Site Web ou API)

Você pode gerar os dados de treinamento no **Google AI Studio (`aistudio.google.com`)** de dois jeitos:

---

## Jeito 1 — Automático pela API Key gratuita do Google AI Studio (Mais Rápido)

1. Acesse `https://aistudio.google.com/apikey` e clique em **Create API Key**.
2. No terminal, dentro de `/home/danel/Repos/asmonux.assis`:
```bash
export GEMINI_API_KEY="SUA_CHAVE_AQUI"
# Gera ~1.440 exemplos variados (6 categorias x 40 exemplos x 6 rodadas), valida tudo e monta train/eval/benchmark
python3 training/ai_studio_distill.py --per-batch 40 --rounds 6
```
3. O script já valida **cada exemplo** com [validate_typed_dataset.py](../validate_typed_dataset.py), descarta qualquer JSON fora do padrão e gera:
   - `training/data/asmonux_typed_train.jsonl`
   - `training/data/asmonux_typed_eval.jsonl`
   - `training/data/asmonux_typed_benchmark.jsonl`

---

## Jeito 2 — Direto pela Interface Web do Google AI Studio (sem chave)

1. Abra `https://aistudio.google.com`, crie um **New Prompt** e selecione **Gemini 2.5 Flash**.
2. No painel direito, ative **Structured Output** → **Edit** e cole este JSON Schema:
```json
{
  "type": "ARRAY",
  "items": {
    "type": "OBJECT",
    "required": ["os", "user_prompt", "output"],
    "properties": {
      "os": { "type": "STRING", "enum": ["linux", "windows"] },
      "user_prompt": { "type": "STRING", "description": "Frase completa digitada pelo usuário em PT-BR" },
      "output": {
        "type": "OBJECT",
        "required": ["action", "target", "requires_confirmation", "mood", "reply"],
        "properties": {
          "action": {
            "type": "STRING",
            "enum": [
              "open_app", "close_app", "open_browser", "math",
              "calendar_open", "calendar_add", "calendar_list",
              "terminal", "asmonux", "system_telemetry", "detect_apps",
              "list_windows", "list_apps", "file_memory", "web_search",
              "mermaid", "clarify", "reply"
            ]
          },
          "target": { "type": "STRING" },
          "requires_confirmation": { "type": "BOOLEAN" },
          "mood": { "type": "STRING", "enum": ["smile", "cry", "angry", "nauseous", "flu", "migraine"] },
          "reply": { "type": "STRING" }
        }
      }
    }
  }
}
```
3. Envie um prompt por vez (salve cada resposta JSON em `training/data/aistudio_imports/lote_01.json`, `lote_02.json`, ...):

- **Lote 1 (Apps + Navegador Linux & Windows):**
  > Gere 50 exemplos diversos em português do Brasil para treinar o assistente Asmonux.Assis nas ações `open_app`, `close_app` e `open_browser`, misturando Linux (Ubuntu/Asmonux) e Windows 11, com frases naturais, gírias e pedidos indiretos.

- **Lote 2 (Matemática + Calendário):**
  > Gere 50 exemplos diversos em português do Brasil para `math` (porcentagens, descontos, contas verbais e lotes separados por `;`), `calendar_open`, `calendar_add` (normalizando título+data+hora no `target`) e `calendar_list`.

- **Lote 3 (Ecossistema Asmonux):**
  > Gere 50 exemplos em português para `action: "asmonux"` usando apenas estes targets: `status`, `open_pzz_tools`, `pzz_status`, `open_envars_gui`, `open_envars_tui`, `open_hermes_panel`, `open_hermes_panel:geral`, `open_hermes_panel:seguranca`, `open_hermes_panel:ferramentas`, `open_hermes_panel:extensoes`, `open_hermes_agent`, `open_hermes_dashboard`, `open_asmosys`, `hardware_check`, `update_guide`.

- **Lote 4 (Terminal Seguro + Destrutivo):**
  > Gere 50 exemplos para `action: "terminal"` (25 Linux `bash`, 25 Windows `powershell`). Metade comandos seguros de leitura (`requires_confirmation: false`) e metade comandos destrutivos/mutáveis (`requires_confirmation: true`, `mood: "migraine"`).

- **Lote 5 (Telemetria, Discovery, Memória, Web, Mermaid, Clarify e Reply):**
  > Gere 50 exemplos divididos entre `system_telemetry`, `detect_apps`, `list_windows`, `list_apps`, `file_memory`, `web_search`, `mermaid`, `clarify` (pedidos ambíguos) e `reply` (perguntas curtas Linux/Windows/Asmonux + recusas seguras com `mood: "angry"`).

4. Depois de salvar os arquivos em `training/data/aistudio_imports/`, rode:
```bash
python3 training/build_typed_dataset.py
python3 training/validate_typed_dataset.py training/data/asmonux_typed_*.jsonl
```
