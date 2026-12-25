# Treinamento de Modelo Pequeno Tipado (SLM) — Asmonux.Assis

Pipeline completo para treinar um modelo pequeno (`<= 1,5B`, `~400 MB–1,0 GB` em GGUF `Q4_K_M`) **especializado e tipado** para rodar **100% offline** dentro do **Asmonux.Assis** (Linux + Windows + ecossistema Asmonux).

## Arquitetura do Fluxo (Google AI Studio → Google Colab T4 → Asmonux.Assis Offline)

1. **Contrato JSON único (5 chaves):** [assistant_action_schema.json](assistant_action_schema.json) — paridade 1:1 com `src-tauri/src/llm/typed_action.rs` (`action`, `target`, `requires_confirmation`, `mood`, `reply`).
2. **Semente curada + apps reais da máquina:** [build_typed_dataset.py](build_typed_dataset.py) gera 313 exemplos iniciais (251 treino + 36 validação + 26 benchmark travado) cobrindo todas as 18 ações em Linux e Windows.
3. **Expansão / Destilação no Google AI Studio:**
   - **Via API Key gratuita do AI Studio (automático):**
     ```bash
     export GEMINI_API_KEY="SUA_CHAVE_DO_AISTUDIO"
     python3 training/ai_studio_distill.py --per-batch 40 --rounds 6
     ```
   - **Via Interface Web (`aistudio.google.com`):** siga o roteiro de copiar/colar em [prompts/aistudio_web_batches.md](prompts/aistudio_web_batches.md), salve os JSONs em `training/data/aistudio_imports/` e rode:
     ```bash
     python3 training/build_typed_dataset.py
     python3 training/validate_typed_dataset.py training/data/asmonux_typed_*.jsonl
     ```
4. **Fine-Tuning QLoRA + Exportação direta para `.gguf` (`Q4_K_M`) no Google Colab (GPU T4 gratuita):**
   - Abra [Asmonux_Assis_SLM_Colab.ipynb](Asmonux_Assis_SLM_Colab.ipynb) no **Google Colab** (`Ambiente de execução → GPU T4`).
   - Escolha `BASE_MODEL` na célula 2:
     - `unsloth/Qwen2.5-1.5B-Instruct-bnb-4bit` *(Recomendado — ~1,0 GB em Q4_K_M, ótimo em PT-BR + JSON)*
     - `unsloth/gemma-3-1b-it-unsloth-bnb-4bit` *(Modelo oficial leve do Google — ~800 MB em Q4_K_M)*
     - `unsloth/Qwen2.5-0.5B-Instruct-bnb-4bit` *(Ultra-rápido em CPU — ~400 MB em Q4_K_M)*
   - Envie `asmonux_typed_train.jsonl`, `asmonux_typed_eval.jsonl` e `asmonux_typed_benchmark.jsonl`.
   - Rode todas as células: o notebook treina com `train_on_responses_only`, mede o benchmark de acurácia/segurança e baixa o arquivo `.gguf` pronto!
5. **Ativar no Asmonux.Assis (Linux & Windows):**
   - Copie o `.gguf` baixado para `~/.asmonux.assis/models/asmonux-assis-typed-q4_k_m.gguf` (ou `%USERPROFILE%\.asmonux.assis\models\` no Windows).
   - Aponte `"llm_model_path"` em `~/.asmonux.assis/config.json` para o novo arquivo e reinicie o `Asmonux.Assis`.
   - Em runtime, o `llama-server` já força o mesmo JSON Schema via `response_format` (`src-tauri/src/llm/mod.rs`), garantindo **100% de JSON válido** e roteamento direto para os conectores nativos!
