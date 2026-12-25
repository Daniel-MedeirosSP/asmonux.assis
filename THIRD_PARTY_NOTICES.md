# Componentes de terceiros

O Asmonux.Assis roda a IA e o reconhecimento de voz no próprio computador usando os componentes abaixo.
Os motores vão dentro do instalador; os modelos são baixados uma única vez, na primeira abertura,
fixados por commit e conferidos por SHA-256.

## Embutidos no instalador

| Componente | Versão | Licença | Origem |
|---|---|---|---|
| llama.cpp (`llama-server`) | b12977 (1.1.1) | MIT | https://github.com/ggml-org/llama.cpp |
| sherpa-onnx (`sherpa-onnx-offline`) | v2.0.4 | Apache-2.0 | https://github.com/k2-fsa/sherpa-onnx |
| ONNX Runtime (usado pelo sherpa-onnx) | 1.28.2 | MIT | https://github.com/microsoft/onnxruntime |

Os textos completos das licenças ficam ao lado dos binários, em `llama/LICENSE-llama.cpp.txt`,
`sherpa/LICENSE-sherpa-onnx.txt` e `sherpa/LICENSE-onnxruntime.txt`.

## Baixados na primeira abertura

### Qwen2.5-1.5B-Instruct (IA de conversa)

- Autor: Qwen Team, Alibaba Cloud
- Licença: Apache-2.0 — https://www.apache.org/licenses/LICENSE-2.0
- Arquivo: `qwen2.5-1.5b-instruct-q4_k_m.gguf` (quantização GGUF publicada pelo Qwen Team)
- Origem: https://huggingface.co/Qwen/Qwen2.5-1.5B-Instruct-GGUF

### NVIDIA Parakeet TDT 0.6B v3 (reconhecimento de voz)

- Autor: NVIDIA
- Licença: Creative Commons Attribution 4.0 International (CC-BY-4.0) — https://creativecommons.org/licenses/by/4.0/
- Modelo original: https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3
- Alterações: o modelo foi convertido para ONNX e quantizado em int8 pelo projeto sherpa-onnx
  (https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8). O Asmonux.Assis usa os
  arquivos convertidos sem outras modificações.
