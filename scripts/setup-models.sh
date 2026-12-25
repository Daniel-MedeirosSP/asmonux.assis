#!/usr/bin/env bash
set -euo pipefail

MODELS_DIR="${ASMONUX_ASSIS_MODELS_DIR:-$HOME/.asmonux.assis/models}"
mkdir -p "$MODELS_DIR"

LLM_URL="https://huggingface.co/Qwen/Qwen2.5-1.5B-Instruct-GGUF/resolve/main/qwen2.5-1.5b-instruct-q4_k_m.gguf"
LLM_FILE="$MODELS_DIR/Qwen2.5-1.5B-Instruct-Q4_K_M.gguf"

# STT: NVIDIA Parakeet TDT 0.6B v3 (ONNX int8 do sherpa-onnx, CC-BY-4.0), fixado por commit + SHA-256.
STT_BASE="https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8/resolve/ed5d745623472f97cfc2e6c2916ee248798fc5a8"
STT_DIR="$MODELS_DIR/parakeet-tdt-0.6b-v3-int8"
STT_FILES=(
  "encoder.int8.onnx 1afbe69c1ffdabee94755f42e4daf1d93549131a3da11356bda84fcef0f2c479"
  "decoder.int8.onnx 0222a86147299d4dee90edf95b6d13827edb42ad8b7c9cf0b2582f030937c0b5"
  "joiner.int8.onnx cbd02f3696e9944970111fb439d9c3fd365a80374565f13f2b9c7007d253fc98"
  "tokens.txt d58544679ea4bc6ac563d1f545eb7d474bd6cfa467f0a6e2c1dc1c7d37e3c35d"
)

TTS_URL="https://huggingface.co/rhasspy/piper-voices/resolve/main/pt/pt_BR/faber/medium/pt_BR-faber-medium.onnx"
TTS_JSON_URL="https://huggingface.co/rhasspy/piper-voices/resolve/main/pt/pt_BR/faber/medium/pt_BR-faber-medium.onnx.json"
TTS_FILE="$MODELS_DIR/pt_BR-faber-medium.onnx"

echo "==> Baixando modelos offline em $MODELS_DIR (orcamento LLM <= 2 GiB)..."

if [ ! -f "$LLM_FILE" ]; then
  curl -fL --progress-bar "$LLM_URL" -o "$LLM_FILE"
fi

LLM_SIZE=$(wc -c < "$LLM_FILE" | tr -d ' ')
MAX_BYTES=2147483648
if [ "$LLM_SIZE" -gt "$MAX_BYTES" ]; then
  echo "ERRO: Modelo LLM ($LLM_SIZE bytes) excede o orcamento de 2 GiB." >&2
  exit 1
fi

mkdir -p "$STT_DIR"
for entry in "${STT_FILES[@]}"; do
  name="${entry%% *}"; sha="${entry##* }"
  if [ ! -f "$STT_DIR/$name" ]; then
    curl -fL --progress-bar "$STT_BASE/$name" -o "$STT_DIR/$name.part"
    echo "$sha  $STT_DIR/$name.part" | shasum -a 256 -c - >/dev/null || { echo "ERRO: SHA-256 de $name nao confere." >&2; rm -f "$STT_DIR/$name.part"; exit 1; }
    mv "$STT_DIR/$name.part" "$STT_DIR/$name"
  fi
done

if [ ! -f "$TTS_FILE" ]; then
  curl -fL --progress-bar "$TTS_URL" -o "$TTS_FILE"
  curl -fsSL "$TTS_JSON_URL" -o "${TTS_FILE}.json" || true
fi

echo "==> Setup offline concluido com sucesso!"
ls -lh "$MODELS_DIR"
