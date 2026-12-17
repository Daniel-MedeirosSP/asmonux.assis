# ADR-002: Ciclo de Vida On-Demand da LLM Local (≤ 2 GB)

## Status
Aprovado.

## Contexto
O usuário exige uma LLM local rodando em até **2 GB** e uma chave de **liga/desliga** onde a LLM permaneça desligada quando não há solicitação direta no widget, ligando rapidamente sob demanda quando acionada.

## Decisão
1. **Orçamento Estrito de Modelo:** Validar em runtime que o arquivo `.gguf` configurado possui tamanho `<= 2_147_483_648` bytes (2 GiB). Modelo padrão recomendado: `Qwen2.5-1.5B-Instruct-Q4_K_M.gguf` (~1.1 GB disco, ~1.5–1.8 GB RAM com `-c 4096`).
2. **Chave de Energia em 3 Estados (`LlmPowerMode`):**
   - `Auto` (padrão): processo `llama-server` permanece desligado (`0 MB` RAM) quando ocioso; ao receber consulta que exige raciocínio generativo, `ensure_ready()` inicia o `llama-server` com `--mmap` e aguarda `/health`; após `idle_shutdown_secs` (padrão 15s) sem atividade, o watchdog encerra o processo automaticamente.
   - `On`: mantém `llama-server` ativo continuamente até o usuário alternar.
   - `Off`: encerra imediatamente o processo e bloqueia inicialização automática até ser religado; ações determinísticas continuam funcionando via `FastIntentRouter`.
3. **Garantia de SLA ≤ 5s:** Comandos determinísticos (memória, abrir apps/arquivos, pesquisar, listar janelas, consultar histórico de arquivos) são resolvidos pelo `FastIntentRouter` em `< 200ms` sem acordar a LLM.

## Consequências
- Consumo de RAM de LLM cai a `0 MB` em repouso.
- O usuário pode acompanhar o estado em tempo real (`Off`, `Starting`, `Ready`, `Generating`, `CoolingDown`, `MissingModel`).
