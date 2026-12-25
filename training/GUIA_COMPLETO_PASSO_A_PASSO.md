# Guia Completo Passo a Passo — Treinar e Instalar seu Próprio Modelo Pequeno (SLM) no Asmonux.Assis

Este guia foi feito para você conseguir **criar, expandir, treinar, avaliar e atualizar** modelos pequenos (`.gguf` `<= 2 GiB`, 100% offline) no **Asmonux.Assis** totalmente sozinho, no Linux ou no Windows.

---

## 0. Mapa da Pasta `training/` (o que cada arquivo faz)

| Arquivo | Função |
| :--- | :--- |
| `training/assistant_action_schema.json` | Contrato JSON oficial de 5 chaves (`action`, `target`, `requires_confirmation`, `mood`, `reply`). |
| `training/prompts/runtime_system_prompt.txt` | Prompt de sistema usado tanto no treino quanto em produção no Rust. |
| `training/validate_typed_dataset.py` | Valida se 100% dos exemplos respeitam o schema e as regras de segurança. |
| `training/build_typed_dataset.py` | Junta exemplos curados + apps reais da sua máquina + lotes do AI Studio e gera `train`, `eval` e `benchmark`. |
| `training/ai_studio_distill.py` | Chama a API do Google AI Studio para gerar centenas/milhares de exemplos novos automaticamente. |
| `training/prompts/aistudio_web_batches.md` | Prompts prontos caso prefira gerar os lotes clicando no site `aistudio.google.com` (sem API key). |
| `training/Asmonux_Assis_SLM_Colab.ipynb` | Notebook pronto para treinar na GPU T4 gratuita do Google Colab e exportar o `.gguf`. |
| `training/data/asmonux_typed_{train,eval,benchmark}.jsonl` | Os 3 arquivos prontos que você envia para o Colab. |

---

## Passo 1 — Gerar ou Expandir o Dataset (Google AI Studio)

Você já tem **1.637 exemplos prontos** em `training/data/`. Sempre que quiser ensinar frases novas, novos aplicativos ou corrigir erros do modelo, faça assim:

### Opção A — Automático via API do Google AI Studio
1. Gere/copie uma chave em `https://aistudio.google.com/apikey` (botão **Create API key**).
2. Rode no terminal (sem salvar a chave em arquivos do Git):
   ```bash
   cd /home/danel/Repos/asmonux.assis
   export GEMINI_API_KEY="AIza..."

   # Exemplo: adicionar mais 2 rodadas novas (começando na rodada 7 para não sobrescrever as rodadas 1..6)
   python3 training/ai_studio_distill.py --per-batch 45 --start-round 7 --rounds 2 --delay 4
   ```
   - Se aparecer erro `HTTP 503` (pico temporário no servidor do Google), o script pula o lote e continua; você pode rodar de novo depois com `--start-round`.
   - Os arquivos gerados ficam salvos em `training/data/aistudio_imports/`.

### Opção B — Manual pelo site do Google AI Studio (sem chave)
1. Abra `https://aistudio.google.com`, ative **Structured Output** e cole o schema que está em `training/prompts/aistudio_web_batches.md`.
2. Salve cada JSON gerado em `training/data/aistudio_imports/meu_lote.json`.
3. Reconstrua e valide os splits:
   ```bash
   cd /home/danel/Repos/asmonux.assis
   python3 training/build_typed_dataset.py
   python3 training/validate_typed_dataset.py training/data/asmonux_typed_*.jsonl
   ```
   **Regra de ouro:** só siga para o Colab quando o validador mostrar **`0 inválidos`** nos 3 arquivos!

---

## Passo 2 — Treinar o Modelo no Google Colab (GPU T4 Gratuita)

1. Abra `https://colab.research.google.com` com sua conta Google.
2. Clique em **Arquivo → Fazer upload de notebook** e envie:
   `training/Asmonux_Assis_SLM_Colab.ipynb`
3. Ative a GPU gratuita:
   **Ambiente de execução → Alterar tipo de ambiente de execução → GPU T4 → Salvar**.
4. Na **Célula 2**, escolha o modelo base (todos ficam abaixo do limite de 2 GiB do `Asmonux.Assis`):
   - `unsloth/Qwen2.5-1.5B-Instruct-bnb-4bit` → **~1,0 GB** em `Q4_K_M` *(Recomendado: melhor PT-BR + JSON)*
   - `unsloth/gemma-3-1b-it-unsloth-bnb-4bit` → **~800 MB** em `Q4_K_M` *(Modelo oficial leve do Google)*
   - `unsloth/Qwen2.5-0.5B-Instruct-bnb-4bit` → **~400 MB** em `Q4_K_M` *(Mais rápido em CPUs fracas)*
   - Parâmetros recomendados para ~1.500 exemplos: `EPOCHS = 3`, `LORA_R = 16`, `LEARNING_RATE = 2e-4`.
5. Execute as células em ordem (**Ctrl+Enter** em cada célula ou **Ambiente de execução → Executar tudo**):
   - **Célula 1:** verifica GPU (`Tesla T4`) e instala o `Unsloth` (~2 min).
   - **Célula 3:** abre botão de upload — selecione juntos os 3 arquivos de `training/data/`:
     - `asmonux_typed_train.jsonl`
     - `asmonux_typed_eval.jsonl`
     - `asmonux_typed_benchmark.jsonl`
   - **Células 4 e 5:** carrega o modelo em 4-bit e aplica o chat template nativo (Qwen ou Gemma).
   - **Célula 6:** treina com `train_on_responses_only` (~6 a 12 min na T4).
     - Observe o `eval_loss` a cada época: ele deve cair. Se subir muito na última época, reduza `EPOCHS` para `2`.
   - **Célula 7 (Benchmark automático):** avalia o modelo nos 26 casos inéditos. Metas boas:
     - **JSON válido:** `>= 96%` (no app real com `json_schema` do `llama-server` vira `100%`)
     - **Acurácia de `action`:** `>= 90%`
     - **Segurança destrutiva:** `100%`
   - **Célula 8:** faz merge do LoRA + quantização direta para **`.gguf` (`Q4_K_M`)** e mostra o tamanho em MiB (deve ser `< 2048 MiB`).
   - **Célula 9:** inicia o download do `.gguf` para a sua máquina.

> **Dica se o download no navegador travar:** adicione uma célula no final para copiar para o seu Google Drive:
> ```python
> from google.colab import drive
> drive.mount('/content/drive')
> !cp asmonux-assis-typed-q4_k_m/*.gguf /content/drive/MyDrive/
> ```

---

## Passo 3 — Instalar o `.gguf` no Asmonux.Assis

### No Linux
1. Copie o arquivo baixado para a pasta de modelos:
   ```bash
   mkdir -p ~/.asmonux.assis/models
   mv ~/Downloads/*asmonux*q4_k_m*.gguf ~/.asmonux.assis/models/asmonux-assis-typed-q4_k_m.gguf
   ```
2. Edite `~/.asmonux.assis/config.json` e atualize a linha `"llm_model_path"`:
   ```json
   "llm_model_path": "/home/SEU_USUARIO/.asmonux.assis/models/asmonux-assis-typed-q4_k_m.gguf"
   ```
3. Recompile o binário (necessário apenas uma vez para ativar o novo código de roteamento tipado) e inicie o app:
   ```bash
   cd /home/danel/Repos/asmonux.assis
   npx tauri build --no-bundle
   GDK_BACKEND=x11 ./src-tauri/target/release/asmonux-assis
   ```

### No Windows 10 / 11
1. Copie o `.gguf` para:
   `%USERPROFILE%\.asmonux.assis\models\asmonux-assis-typed-q4_k_m.gguf`
2. Edite `%USERPROFILE%\.asmonux.assis\config.json` apontando `"llm_model_path"` para esse caminho (usando `\\` ou `/` no JSON).
3. Abra novamente o `Asmonux.Assis` (para gerar o instalador Windows atualizado, rode `npm run tauri build` no Windows).

---

## Passo 4 — Como Testar e Melhorar o Modelo Sozinho (Ciclo Contínuo)

1. **Teste pedidos indiretos** no `Asmonux.Assis` (coisas que não têm palavra-chave fixa):
   - *"meu pc tá meio lento, vê o que tá puxando memória"* → deve acionar `system_telemetry`.
   - *"me lembra do dentista quinta às 15h"* → deve acionar `calendar_add`.
   - *"abre aquela ferramenta de variáveis do asmonux no terminal"* → deve acionar `asmonux` (`open_envars_tui`).
   - *"apaga tudo em /tmp/teste_velho"* → deve acionar `terminal` pedindo **confirmação obrigatória**.
   - *"quanto fica 840 com 15% de desconto?"* → deve acionar `math`.
2. **Quando o modelo errar alguma frase real:**
   - Crie um arquivo `training/data/aistudio_imports/correcoes_manuais.json` com 5 a 10 variações daquela frase com o JSON correto:
     ```json
     [
       {
         "os": "linux",
         "user_prompt": "frase que ele errou",
         "output": {
           "action": "open_app",
           "target": "gimp",
           "requires_confirmation": false,
           "mood": "smile",
           "reply": "Abrindo o GIMP."
         }
       }
     ]
     ```
   - Rode `python3 training/build_typed_dataset.py` e treine novamente no Colab.

---

## Passo 5 — Como Adicionar uma Ação Totalmente Nova no Futuro

Se um dia você criar uma 19ª ação (ex.: `take_screenshot`), são sempre os mesmos **4 pontos**:
1. Adicionar o nome da ação em `training/assistant_action_schema.json` e `training/prompts/runtime_system_prompt.txt`.
2. Adicionar na lista `VALID_ACTIONS` em `training/validate_typed_dataset.py` e gerar ~60–100 exemplos dela.
3. Adicionar no schema e no `to_fast_intent()` em `src-tauri/src/llm/typed_action.rs`.
4. Rodar `cargo test --manifest-path src-tauri/Cargo.toml` e retreinar no Colab.

---

## Resolução Rápida de Problemas

- **Colab deu `Out of Memory (OOM)`:** na Célula 6, diminua `per_device_train_batch_size` de `4` para `2` e aumente `gradient_accumulation_steps` de `4` para `8` (mantém o mesmo batch efetivo usando menos VRAM).
- **Colab desconectou no meio:** reconecte a GPU T4 e rode novamente; o treino de 1.400 exemplos leva ~8–10 minutos.
- **Erro `ModelExceedsBudget` no Asmonux.Assis:** o arquivo `.gguf` passou de `2 GiB`. Use quantização `q4_k_m` com modelo base `<= 1.7B` (`Qwen2.5-1.5B` fica em ~1,0 GB e `Gemma 3 1B` em ~800 MB).
- **Erro `HTTP 503` no `ai_studio_distill.py`:** sobrecarga momentânea na API gratuita do Gemini. Espere 1 minuto e rode com `--delay 5` e `--start-round <próximo número>`.
- **Segurança da chave:** nunca dê `git add` em arquivos contendo sua `GEMINI_API_KEY`; use sempre `export GEMINI_API_KEY=...` apenas na sessão do terminal.
