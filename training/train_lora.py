#!/usr/bin/env python3
"""
Fine-tuning LoRA leve para criar o modelo especializado em Linux & Ecossistema Asmonux
compatível com o orçamento <= 2 GiB do Asmonux.Assis (`llama-server` / GGUF Q4_K_M).

Modelos recomendados (leves e rápidos):
  - Qwen/Qwen2.5-0.5B-Instruct  (~390 MB em Q4_K_M — treina até em CPU com 30 GiB RAM!)
  - Qwen/Qwen2.5-1.5B-Instruct  (~1.0 GB em Q4_K_M — melhor qualidade, ideal em GPU ou CPU com paciência)

Uso:
  python3 training/train_lora.py --base-model Qwen/Qwen2.5-0.5B-Instruct --epochs 4
"""

import argparse
from pathlib import Path
import torch
from datasets import load_dataset
from peft import LoraConfig, get_peft_model
from transformers import AutoModelForCausalLM, AutoTokenizer, TrainingArguments
from trl import SFTTrainer

ROOT = Path(__file__).resolve().parent


def parse_args():
    p = argparse.ArgumentParser(description="Treina modelo light LoRA (Linux + Asmonux)")
    p.add_argument(
        "--base-model",
        default="Qwen/Qwen2.5-0.5B-Instruct",
        help="Modelo base leve do Hugging Face (ex.: Qwen/Qwen2.5-0.5B-Instruct ou Qwen/Qwen2.5-1.5B-Instruct)",
    )
    p.add_argument("--train-file", default=str(ROOT / "data" / "asmonux_linux_train.jsonl"))
    p.add_argument("--eval-file", default=str(ROOT / "data" / "asmonux_linux_eval.jsonl"))
    p.add_argument("--output-dir", default=str(ROOT / "out" / "asmonux-light-lora"))
    p.add_argument("--merged-dir", default=str(ROOT / "out" / "asmonux-light-merged"))
    p.add_argument("--epochs", type=int, default=4)
    p.add_argument("--lr", type=float, default=2e-4)
    p.add_argument("--batch-size", type=int, default=2)
    p.add_argument("--grad-accum", type=int, default=4)
    p.add_argument("--max-seq-len", type=int, default=512)
    p.add_argument("--lora-r", type=int, default=16)
    return p.parse_args()


def main():
    args = parse_args()
    has_cuda = torch.cuda.is_available()
    dtype = torch.bfloat16 if has_cuda and torch.cuda.is_bf16_supported() else (torch.float16 if has_cuda else torch.float32)

    print(f"[Asmonux Light Train] base={args.base_model} | device={'GPU' if has_cuda else 'CPU'} | dtype={dtype}")

    tokenizer = AutoTokenizer.from_pretrained(args.base_model, use_fast=True)
    if tokenizer.pad_token is None:
        tokenizer.pad_token = tokenizer.eos_token

    model = AutoModelForCausalLM.from_pretrained(
        args.base_model,
        torch_dtype=dtype,
        device_map="auto" if has_cuda else None,
    )

    lora_cfg = LoraConfig(
        r=args.lora_r,
        lora_alpha=args.lora_r * 2,
        lora_dropout=0.05,
        bias="none",
        task_type="CAUSAL_LM",
        target_modules=["q_proj", "k_proj", "v_proj", "o_proj", "gate_proj", "up_proj", "down_proj"],
    )
    model = get_peft_model(model, lora_cfg)
    model.print_trainable_parameters()

    dataset = load_dataset(
        "json",
        data_files={"train": args.train_file, "validation": args.eval_file},
    )

    def format_chat(example):
        return {
            "text": tokenizer.apply_chat_template(
                example["messages"], tokenize=False, add_generation_prompt=False
            )
        }

    dataset = dataset.map(format_chat, remove_columns=["messages"])

    train_args = TrainingArguments(
        output_dir=args.output_dir,
        num_train_epochs=args.epochs,
        per_device_train_batch_size=args.batch_size,
        gradient_accumulation_steps=args.grad_accum,
        learning_rate=args.lr,
        warmup_ratio=0.08,
        logging_steps=5,
        eval_strategy="epoch",
        save_strategy="epoch",
        bf16=(dtype == torch.bfloat16),
        fp16=(dtype == torch.float16),
        use_cpu=(not has_cuda),
        report_to="none",
    )

    trainer = SFTTrainer(
        model=model,
        args=train_args,
        train_dataset=dataset["train"],
        eval_dataset=dataset["validation"],
        processing_class=tokenizer,
        dataset_text_field="text",
        max_seq_length=args.max_seq_len,
    )

    trainer.train()

    print(f"[Asmonux Light Train] Salvando adaptador LoRA em {args.output_dir}")
    trainer.model.save_pretrained(args.output_dir)
    tokenizer.save_pretrained(args.output_dir)

    print(f"[Asmonux Light Train] Fazendo merge LoRA -> modelo completo em {args.merged_dir}")
    merged = trainer.model.merge_and_unload()
    Path(args.merged_dir).mkdir(parents=True, exist_ok=True)
    merged.save_pretrained(args.merged_dir, safe_serialization=True)
    tokenizer.save_pretrained(args.merged_dir)

    print("\nPronto! Próximo passo para gerar o GGUF Q4_K_M para o Asmonux.Assis:")
    print(f"  python3 llama.cpp/convert_hf_to_gguf.py {args.merged_dir} --outfile training/out/asmonux-light-f16.gguf --outtype f16")
    print("  llama-quantize training/out/asmonux-light-f16.gguf ~/.asmonux.assis/models/asmonux-linux-light-q4_k_m.gguf Q4_K_M")


if __name__ == "__main__":
    main()
