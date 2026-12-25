# Segurança (Política B) & Privacidade

O Asmonux.Assis opera sob o princípio **Offline-First & Zero-Trust Local**, aplicando defesa em profundidade em todas as fronteiras com rede externa, sistema de arquivos e terminal.

## 1. Política B de Segurança Web (`src-tauri/src/safety/`)

```mermaid
flowchart TD
    IN["URL ou Consulta Web"] --> SCH{"Esquema http/https?"}
    SCH -- Não --> BLK["Bloqueado (DisallowedScheme)"]
    SCH -- Sim --> TLD{"TLD Dark Web (.onion/.i2p/.loki)?"}
    TLD -- Sim --> BLK2["Bloqueado (DarkWebBlocked)"]
    TLD -- Não --> SSRF{"Host local ou IP privado/loopback?"}
    SSRF -- Sim --> BLK3["Bloqueado (Anti-SSRF)"]
    SSRF -- Não --> DENY{"Denylist / Categoria Imprópria?"}
    DENY -- Sim --> BLK4["Bloqueado (Policy B + Avatar Angry/Nauseous)"]
    DENY -- Não --> SAFE["SafeSearch Forçado + Sanitização HTML"]
```

### Controles Aplicados

1. **Bloqueio de Categorias Impróprias:** `denylist.rs` bloqueia domínios e palavras-chave ligadas a pornografia/NSFW, gore/violência extrema, hacking malicioso/warez/exploit markets e dark web (`.onion`, `.i2p`, `.loki`, `.bit`, `tor2web`).
2. **Proteção Anti-SSRF:** bloqueia `localhost`, `.local`, `.internal`, loopback (`127.0.0.0/8`, `::1`), RFC1918 (`10/8`, `172.16/12`, `192.168/16`), link-local/metadata (`169.254.0.0/16`, `fe80::/10`) e multicast — inclusive após redirecionamentos HTTP.
3. **SafeSearch Obrigatório:** toda pesquisa disparada no navegador padrão força parâmetros estritos (`kp=1` no DuckDuckGo, `safe=active` no Google, `adlt=strict` no Bing, `safesearch=strict` no Brave).
4. **Anti-Prompt-Injection:** `sanitize_html_for_llm()` remove `<script>`, `<style>`, comentários e caracteres invisíveis Unicode, encapsulando o conteúdo dentro de `[UNTRUSTED_WEB_DATA] ... [/UNTRUSTED_WEB_DATA]`.

## 2. Segurança de Terminal & BrowserBridge

- **Terminal (`terminal.rs`):** comandos são classificados em `SafeReadOnly`, `RequiresConfirmation` (exige aprovação explícita HITL no widget) ou `BlockedDangerous` (bloqueio permanente para comandos destrutivos como `rm -rf /`, `mkfs`, `format c:`).
- **BrowserBridge (`browser_bridge.rs`):** escuta exclusivamente em `127.0.0.1:47891` e exige o cabeçalho `X-Asmonux-Assis-Token` (UUID v4 gerado em `~/.asmonux.assis/config.json`).
- **Logs Auditáveis:** todo bloqueio de segurança é registrado paralelamente em `logs/errors.txt` sem contaminar a memória conversacional de `logs/interactions.txt`.
