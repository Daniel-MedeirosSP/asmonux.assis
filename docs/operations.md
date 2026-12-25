# Operação, Modelos Offline & SLA

## 1. Setup de Modelos Offline (Orçamento ≤ 2 GiB)

No app instalado (`npm run dist`) a LLM e o modelo de voz (Parakeet TDT) são baixados sozinhos na
primeira abertura, com progresso, retomada e conferência de SHA-256 (`src-tauri/src/model_installer.rs`);
o `llama-server` e o `sherpa-onnx-offline` já vêm dentro do app. Os scripts abaixo servem para
desenvolvimento e para baixar também a voz de leitura (TTS).

Os scripts automatizados baixam e validam os modelos locais em `~/.asmonux.assis/models/`:

=== "macOS / Linux"

    ```bash
    bash scripts/setup-models.sh
    ```

=== "Windows (PowerShell)"

    ```powershell
    powershell -ExecutionPolicy Bypass -File scripts/setup-models.ps1
    ```

| Componente | Modelo Padrão | Orçamento / Limite |
|---|---|---|
| **LLM Local** | `Qwen2.5-1.5B-Instruct-Q4_K_M.gguf` | `<= 2 GiB` validado em runtime (`MAX_LLM_MODEL_BYTES`) |
| **STT Offline** | NVIDIA Parakeet TDT 0.6B v3, ONNX int8 (`sherpa-onnx`) | ~640 MB em disco · 25 línguas (pt incluído) · CC-BY-4.0 |
| **TTS Offline** | `pt_BR-faber-medium.onnx` (`piper`) | ~60 MB + fallback offline nativo do SO |

### Reconhecimento de voz: Parakeet TDT (medições)

Medido em MacBook Pro M2 Pro, `sherpa-onnx-offline` v2.0.4, 4 threads de CPU, frases geradas com as
vozes pt-BR do macOS:

- **Velocidade:** ~0,1 s para 3 s de áudio (RTF ≈ 0,035); cada pedido leva ~1–1,7 s no total porque o
  modelo é carregado do disco a cada transcrição.
- **Qualidade:** com uma voz pt-BR natural (Luciana), as 4 frases saíram exatas ("Abra a calculadora, por
  favor.", "Qual é o consumo de memória do computador agora?"...). Com vozes sintéticas mais robóticas
  (Eddy, Flo, Reed), o modelo confundiu partes com inglês ("Fetch Microsoft Excel"). Voz humana real
  ainda precisa ser testada.

### Escolha do modelo LLM (medições)

Medido em MacBook Pro M2 Pro, 16 GB, `llama-server` 1.1.1 com os mesmos parâmetros do app
(contexto 4096, GPU, prompt de sistema do Asmonux.Assis, 6 perguntas em português):

| Modelo (Q4_K_M) | Arquivo | Licença | Subida (1ª / seguintes) | Resposta média | Velocidade | Português |
|---|---|---|---|---|---|---|
| Qwen2.5-1.5B-Instruct (padrão atual) | 1,04 GiB | Apache 2.0 | 8,4 s / ~1 s | 0,45 s | ~100 tok/s | bom; tags de humor irregulares, recusou pedidos simples com prompt mais rígido |
| Qwen3-1.7B (raciocínio desligado) | 1,03 GiB | Apache 2.0 | 1,5 s / ~0,7 s | 0,5 s | ~98 tok/s | bom; segue o formato (tag de humor) em todas as respostas |
| IBM Granite 4.0 H Micro (3B) | 1,81 GiB | Apache 2.0 | 2,1 s / ~0,8 s | 1,1–2,0 s (máx. 3,8 s) | ~42 tok/s | melhor conteúdo técnico; mais lento, perto do SLA de 5 s |
| IBM Granite 4.0 H 1B | 0,84 GiB | Apache 2.0 | 1,1 s / ~0,5 s | 0,8 s | ~63 tok/s | mais fraco; uma resposta veio vazia |

Modelos com raciocínio (Qwen3, Granite) gastariam os tokens da resposta "pensando": o app inicia o
`llama-server` com `--reasoning-budget 0`. Sem isso, o Qwen3 ficou ~3x mais lento e deixou respostas vazias.

## 2. Comandos de Desenvolvimento & Build

```bash
# Instalar dependências frontend
npm install

# Rodar suíte de testes Rust (Core, Segurança, Memória, Logging, Mermaid)
cd src-tauri && cargo test

# Rodar checagem TypeScript, testes Vitest e build Vite
cd .. && npx tsc --noEmit && npm test && npm run build

# Gerar instaladores nativos Tauri (.app / .dmg / .msi / .AppImage)
npm run tauri build

# Validar documentação Docs-as-Code localmente
mkdocs build --strict
```

## 3. Tabela de SLA (`<= 5s`)

| Operação | Caminho de Execução | Meta de Latência |
|---|---|---|
| Telemetria RAM/CPU | `FastIntentRouter` → `sysinfo` | `< 100 ms` |
| Abrir app / planilha / busca | `FastIntentRouter` → `open_target` | `< 200 ms` |
| Recall de memória de arquivos | `TxtMemoryStore` (BM25) | `< 50 ms` |
| Gravação paralela `.txt` | `DualAsyncLogger` (`mpsc`) | `< 1 ms` (não bloqueante) |
| Acordar LLM `Auto` + resposta | `LlmLifecycleManager` (`--mmap`) | `<= 5 s` |

## 4. Troubleshooting Rápido

- **macOS (Janelas Abertas):** caso `list_open_windows` peça permissão, habilite o aplicativo em *Ajustes do Sistema → Privacidade e Segurança → Acessibilidade / Automação*.
- **Linux (Wayland):** em sessões Wayland puras sem XWayland/`wmctrl`, utilize o **BrowserBridge** para leitura de páginas web ou execute sob sessão X11 para automação global de janelas.
- **Modelo > 2 GiB:** o `LlmLifecycleManager` recusa carregar qualquer `.gguf` acima de `2_147_483_648` bytes para preservar estabilidade e tempo de resposta.
