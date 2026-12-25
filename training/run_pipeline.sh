#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BASE_MODEL="${1:-Qwen/Qwen2.5-0.5B-Instruct}"
EPOCHS="${EPOCHS:-4}"

echo "=== 1/3 Gerando dataset Linux + Ecossistema Asmonux ==="
python3 "$SCRIPT_DIR/build_dataset.py"

echo "=== 2/3 Preparando ambiente isolado (.venv-train) com uv ==="
VENV_DIR="$SCRIPT_DIR/.venv-train"
if [ ! -d "$VENV_DIR" ]; then
  uv venv "$VENV_DIR" --python 3.12
  uv pip install --python "$VENV_DIR/bin/python" torch transformers peft trl datasets accelerate sentencepiece protobuf
fi

echo "=== 3/3 Iniciando fine-tuning LoRA ($BASE_MODEL, $EPOCHS épocas) ==="
"$VENV_DIR/bin/python" "$SCRIPT_DIR/train_lora.py" \
  --base-model "$BASE_MODEL" \
  --epochs "$EPOCHS"

echo ""
echo "Treino concluído! Para gerar o GGUF Q4_K_M e usar no Asmonux.Assis:"
echo "  1) Converta training/out/asmonux-light-merged para GGUF com llama.cpp/convert_hf_to_gguf.py"
echo "  2) Quantize para Q4_K_M (~390 MB no 0.5B ou ~1.0 GB no 1.5B) e salve em ~/.asmonux.assis/models/"
echo "  3) Aponte 'llm_model_path' em ~/.asmonux.assis/config.json para o novo .gguf!"
