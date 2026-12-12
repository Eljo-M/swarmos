# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>

"""Tune a 4-bit model on one local GPU and export the adapter and Q4_K_M model."""

import argparse
import json
import re
from collections import Counter
from pathlib import Path

if __package__:
    from .trajectory_exporter import clean_text, parse, require
else:
    from trajectory_exporter import clean_text, parse, require


# Context, adapter rank, generations per prompt. These are starting settings.
PROFILES = {"8gb": (1024, 8, 2), "16gb": (2048, 16, 4)}


def message(value, role):
    require(isinstance(value, dict) and value.keys() == {"role", "content"})
    require(value["role"] == role)
    return clean_text(value["content"])


def load_rows(path, mode):
    rows = []
    with path.open(encoding="utf-8") as stream:
        for line in stream:
            row = parse(line)
            require(isinstance(row, dict))
            if mode == "sft":
                require(row.keys() == {"messages"})
                user, answer = row["messages"]
                message(user, "user")
                message(answer, "assistant")
            else:
                prompt, = row["prompt"]
                message(prompt, "user")
                if mode == "dpo":
                    require(row.keys() == {"prompt", "chosen", "rejected"})
                    chosen, = row["chosen"]
                    rejected, = row["rejected"]
                    require(message(chosen, "assistant").strip() != message(rejected, "assistant").strip())
                else:
                    require(row.keys() == {"prompt", "ground_truth"})
                    clean_text(row["ground_truth"])
            rows.append(row)
    if not rows:
        raise ValueError(f"no {mode} examples")
    return rows


def reference_reward(completions, ground_truth, **kwargs):
    """Exact agreement earns 1. Partial credit is half the token overlap F1."""
    scores = []
    for completion, target in zip(completions, ground_truth, strict=True):
        text = completion[0]["content"] if isinstance(completion, list) else completion
        if text.strip() == target.strip():
            scores.append(1.0)
        else:
            actual = Counter(re.findall(r"\w+|[^\w\s]", text))
            expected = Counter(re.findall(r"\w+|[^\w\s]", target))
            scores.append((actual & expected).total() / max(1, actual.total() + expected.total()))
    return scores


def check_lengths(rows, mode, tokenizer, context):
    """Avoid silently cutting off answers, collapsing pairs or overflowing rollouts."""
    for i, row in enumerate(rows, 1):
        if mode == "sft":
            chats = [row["messages"]]
        elif mode == "dpo":
            chats = [row["prompt"] + row[k] for k in ("chosen", "rejected")]
        else:
            chats = [row["prompt"]]
        tokenized = [tokenizer.apply_chat_template(
            chat, tokenize=True, add_generation_prompt=mode == "grpo", return_dict=False
        ) for chat in chats]
        reserve = context // 4 if mode == "grpo" else 0
        if any(len(tokens) + reserve > context for tokens in tokenized):
            raise ValueError(f"row {i} exceeds the selected context window")
        if mode == "dpo" and tokenized[0] == tokenized[1]:
            raise ValueError(f"row {i} has identical tokenized answers")


def write_modelfile(directory, context):
    # Conversion can leave an intermediate 16-bit model next to the requested one.
    files = [p for p in directory.glob("*.gguf") if "q4_k_m" in p.name.lower()]
    if len(files) != 1 or not re.fullmatch(r"[\w.-]+\.gguf", files[0].name):
        raise ValueError("expected one Q4_K_M file with a portable name")
    model = files[0]
    with model.open("rb") as stream:
        if stream.read(4) != b"GGUF":
            raise ValueError("missing GGUF header")
    path = directory / "Modelfile"
    path.write_text(f"FROM ./{model.name}\nPARAMETER num_ctx {context}\n", encoding="utf-8")
    return path


def train(args, rows):
    from unsloth import FastLanguageModel
    import torch
    import trl
    from datasets import Dataset

    if torch.cuda.device_count() != 1:
        raise RuntimeError("select one CUDA device with CUDA_VISIBLE_DEVICES")
    context, rank, generations = PROFILES[args.profile]
    args.out.mkdir(parents=True, exist_ok=False)
    model, tokenizer = FastLanguageModel.from_pretrained(
        model_name=args.model, max_seq_length=context, load_in_4bit=True
    )
    check_lengths(rows, args.mode, tokenizer, context)
    model = FastLanguageModel.get_peft_model(
        model, r=rank, lora_alpha=rank * 2, lora_dropout=0, bias="none",
        target_modules=["q_proj", "k_proj", "v_proj", "o_proj", "gate_proj", "up_proj", "down_proj"],
        use_gradient_checkpointing="unsloth", random_state=42,
    )
    bf16 = torch.cuda.is_bf16_supported()
    common = dict(
        output_dir=str(args.out / "checkpoints"), seed=42, report_to="none",
        per_device_train_batch_size=1, gradient_accumulation_steps=generations if args.mode == "grpo" else 8,
        optim="adamw_8bit", bf16=bf16, fp16=not bf16, gradient_checkpointing=True,
        max_steps=args.max_steps, num_train_epochs=1, logging_steps=1, save_strategy="no",
    )
    inputs = dict(model=model, train_dataset=Dataset.from_list(rows), processing_class=tokenizer)
    if args.mode == "sft":
        config = trl.SFTConfig(**common, max_length=context, learning_rate=2e-4, dataset_num_proc=1)
        trainer = trl.SFTTrainer(**inputs, args=config)
    elif args.mode == "dpo":
        config = trl.DPOConfig(**common, max_length=context, learning_rate=5e-6, dataset_num_proc=1)
        trainer = trl.DPOTrainer(**inputs, args=config, ref_model=None)
    else:
        config = trl.GRPOConfig(
            **common, learning_rate=5e-6, use_vllm=False, num_generations=generations,
            max_completion_length=context // 4, remove_unused_columns=False,
        )
        trainer = trl.GRPOTrainer(**inputs, args=config, reward_funcs=[reference_reward])
    trainer.train()
    adapter = str(args.out / "adapter")
    model.save_pretrained(adapter)
    tokenizer.save_pretrained(adapter)
    model.save_pretrained_gguf(str(args.out / "merged"), tokenizer, quantization_method="q4_k_m")
    return write_modelfile(args.out / "merged_gguf", context)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--data", required=True, type=Path, help="trusted local export directory")
    parser.add_argument("--out", required=True, type=Path, help="new model directory")
    parser.add_argument("--mode", choices=["sft", "dpo", "grpo"], default="sft")
    parser.add_argument("--model", default="unsloth/Qwen2.5-1.5B-Instruct-bnb-4bit")
    parser.add_argument("--profile", choices=PROFILES, default="8gb")
    parser.add_argument("--max-steps", type=int, default=-1, help="positive step limit or -1 for one epoch")
    parser.add_argument("--dry-run", action="store_true", help="validate data without model or GPU imports")
    args = parser.parse_args(argv)
    if args.max_steps == 0 or args.max_steps < -1:
        parser.error("invalid step limit")
    try:
        rows = load_rows(args.data / f"{args.mode}.jsonl", args.mode)
    except (KeyError, TypeError, ValueError, OSError, RecursionError):
        parser.error(f"missing, empty or invalid {args.mode} data")
    if args.dry_run:
        print(json.dumps({"mode": args.mode, "rows": len(rows), "profile": args.profile}))
    else:
        print(train(args, rows))


if __name__ == "__main__":
    main()
