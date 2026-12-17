# ADR-003: Logging Paralelo Separado (.txt) & Memória Incremental

## Status
Aprovado.

## Contexto
Toda interação deve gerar log em `.txt` acessível pela LLM como memória (capturando arquivos abertos, alterados e consumidos), e todo erro da aplicação deve gerar um log `.txt` separado, criado paralelamente, contendo exclusivamente os erros e a ação mal realizada.

## Decisão
Implementar `DualAsyncLogger` em Rust utilizando **dois canais MPSC e dois workers assíncronos totalmente independentes**:
- Worker 1 (`interactions_worker`): escreve exclusivamente em `logs/interactions.txt` com campos estruturados (`timestamp`, `intent`, `user_input`, `assistant_response`, `llm_state`, `avatar_mood`, `files_opened`, `files_modified`, `files_consumed`).
- Worker 2 (`errors_worker`): escreve exclusivamente em `logs/errors.txt` com campos estruturados (`timestamp`, `failed_action`, `module`, `error_code`, `details`).
- `TxtMemoryStore`: indexa `logs/interactions.txt` em memória usando pontuação BM25/léxica + rastreio de arquivos (`opened`, `modified`, `consumed`), respondendo consultas em `< 20ms` sem estourar o contexto da LLM.

## Consequências
- Isolamento físico e de concorrência entre logs de interação e logs de erro.
- Latência de gravação não bloqueante (`< 1ms` no hot path da UI).
- Memória transparente, editável e auditável em arquivo `.txt` puro.
