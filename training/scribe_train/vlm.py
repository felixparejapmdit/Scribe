"""Vision-language candidates (M13/M14): Qwen3-VL-2B-Instruct and PaddleOCR-VL-1.6.

Models load only from the pinned, checksum-verified model cache (model-manifests/), or from a fine-tuning
run directory that holds a LoRA adapter on top of one of them. Processors are built image-only: Scribe never
sends video, so torchvision is not needed.
"""

from __future__ import annotations

import json
import math
import pathlib

from . import model_cache  # noqa: F401  (offline shared cache; before transformers)
import torch  # noqa: E402
import transformers as T  # noqa: E402
from safetensors.torch import load_file, save_file  # noqa: E402

FAMILIES = ("qwen3_vl", "paddleocr_vl")
# Faithful transcription only: no translation, correction or completion (PROJECT_DIRECTIVE.md).
PROMPTS = {
    "qwen3_vl": "Transcribe the handwritten text in this image exactly as written, letter by letter. "
    "Keep the original spelling, accents, capitalization and punctuation. Do not translate, correct, "
    "complete or explain anything. Output only the text.",
    "paddleocr_vl": "OCR:",  # the model's own text-recognition task prompt
}
LORA_TARGETS = ("q_proj", "k_proj", "v_proj", "o_proj", "gate_proj", "up_proj", "down_proj")
ADAPTER = "adapter.safetensors"
ADAPTER_META = "adapter.json"


def manifest(model_id: str) -> dict | None:
    path = model_cache.MANIFESTS / f"{model_id}.json"
    return json.loads(path.read_text(encoding="utf-8")) if path.exists() else None


def snapshot_dir(model_id: str) -> pathlib.Path:
    m = manifest(model_id)
    if m is None:
        raise ValueError(f"no manifest model-manifests/{model_id}.json")
    path = model_cache.HUB / ("models--" + m["repo"].replace("/", "--")) / "snapshots" / m["revision"]
    if not path.is_dir():
        raise FileNotFoundError(f"{model_id} is not in the model cache; run training/fetch_models.py fetch {model_id}")
    return path


def family_of(path: pathlib.Path) -> str | None:
    cfg = path / "config.json"
    kind = json.loads(cfg.read_text(encoding="utf-8")).get("model_type") if cfg.exists() else None
    return kind if kind in FAMILIES else None


def resolve(model: str) -> tuple[pathlib.Path, pathlib.Path | None]:
    """(base model directory, adapter directory or None) for a manifest ID, a model directory or a run checkpoint."""
    if manifest(model):
        return snapshot_dir(model), None
    path = pathlib.Path(model)
    if (path / ADAPTER_META).exists():
        meta = json.loads((path / ADAPTER_META).read_text(encoding="utf-8"))
        return snapshot_dir(meta["base"]), path
    return path, None


def is_vlm(model: str) -> bool:
    try:
        return family_of(resolve(model)[0]) is not None
    except (ValueError, FileNotFoundError, OSError):
        return False


class _ImageOnlyQwen3VLProcessor(T.Qwen3VLProcessor):
    def check_argument_for_proper_class(self, name, arg):
        # The video processor is left out (it needs torchvision); everything else is still checked.
        return None if arg is None else super().check_argument_for_proper_class(name, arg)


def load_processor(path: pathlib.Path, family: str):
    tok = T.AutoTokenizer.from_pretrained(path)
    if (path / "chat_template.json").exists():
        template = json.loads((path / "chat_template.json").read_text(encoding="utf-8"))["chat_template"]
    else:
        template = (path / "chat_template.jinja").read_text(encoding="utf-8")
    if family == "qwen3_vl":
        image = T.Qwen2VLImageProcessorPil.from_pretrained(path)
        return _ImageOnlyQwen3VLProcessor(image_processor=image, tokenizer=tok, video_processor=None, chat_template=template)
    image = T.PaddleOCRVLImageProcessorPil.from_pretrained(path)
    return T.PaddleOCRVLProcessor(image_processor=image, tokenizer=tok, chat_template=template)


def load(model: str, device: torch.device):
    """Returns (processor, model, family). Weights are bf16 on GPU and fp32 on CPU."""
    base, adapter = resolve(model)
    family = family_of(base)
    if family is None:
        raise ValueError(f"{base} is not a supported vision-language model ({', '.join(FAMILIES)})")
    processor = load_processor(base, family)
    dtype = torch.bfloat16 if device.type == "cuda" else torch.float32
    net = T.AutoModelForImageTextToText.from_pretrained(base, dtype=dtype)
    if adapter is not None:
        meta = json.loads((adapter / ADAPTER_META).read_text(encoding="utf-8"))
        add_lora(net, meta["rank"], meta["alpha"])
        load_lora(net, adapter / ADAPTER)
    return processor, net.to(device).eval(), family


def stop_token_id(net) -> int:
    eos = net.generation_config.eos_token_id
    return eos[0] if isinstance(eos, list) else eos


def prompt_inputs(processor, family: str, image):
    messages = [{"role": "user", "content": [{"type": "image", "image": image}, {"type": "text", "text": PROMPTS[family]}]}]
    return processor.apply_chat_template(messages, add_generation_prompt=True, tokenize=True, return_dict=True, return_tensors="pt")


@torch.no_grad()
def predict(net, processor, family: str, images, device: torch.device, max_new_tokens: int = 128) -> list[str]:
    net.eval()
    out = []
    for image in images:
        inputs = prompt_inputs(processor, family, image).to(device)
        ids = net.generate(**inputs, max_new_tokens=max_new_tokens, do_sample=False, use_cache=True)
        out.append(processor.batch_decode(ids[:, inputs["input_ids"].shape[1] :], skip_special_tokens=True)[0].strip())
    return out


# ---- LoRA (written here rather than adding the peft dependency; merge is checked in tests/test_lora.py) ----


class LoRALinear(torch.nn.Module):
    def __init__(self, base: torch.nn.Linear, rank: int, alpha: float):
        super().__init__()
        self.base, self.scale = base, alpha / rank
        dev = base.weight.device
        self.lora_a = torch.nn.Parameter(torch.empty(rank, base.in_features, device=dev, dtype=torch.float32))
        self.lora_b = torch.nn.Parameter(torch.zeros(base.out_features, rank, device=dev, dtype=torch.float32))
        torch.nn.init.kaiming_uniform_(self.lora_a, a=math.sqrt(5))

    def forward(self, x):
        return self.base(x) + ((x.to(self.lora_a.dtype) @ self.lora_a.T) @ self.lora_b.T * self.scale).to(x.dtype)

    def merged(self) -> torch.nn.Linear:
        w = self.base.weight.data.float() + (self.lora_b @ self.lora_a).float() * self.scale
        self.base.weight.data = w.to(self.base.weight.dtype)
        return self.base


def _targets(net):
    for name, mod in net.named_modules():
        if ".language_model." in f".{name}" and isinstance(mod, torch.nn.Linear) and name.rsplit(".", 1)[-1] in LORA_TARGETS:
            yield name, mod


def add_lora(net, rank: int, alpha: float) -> int:
    """Freezes the whole model and wraps every language-model projection. Returns the trainable parameter count."""
    for p in net.parameters():
        p.requires_grad = False
    found = list(_targets(net))
    if not found:
        raise ValueError("no language-model projections found for LoRA")
    for name, mod in found:
        parent, child = name.rsplit(".", 1)
        setattr(net.get_submodule(parent), child, LoRALinear(mod, rank, alpha))
    return sum(p.numel() for p in net.parameters() if p.requires_grad)


def lora_state(net) -> dict:
    return {k: v.detach().contiguous().cpu() for k, v in net.state_dict().items() if ".lora_" in k}


def save_lora(net, dest: pathlib.Path, meta: dict) -> None:
    dest.mkdir(parents=True, exist_ok=True)
    save_file(lora_state(net), dest / ADAPTER)
    (dest / ADAPTER_META).write_text(json.dumps(meta, indent=2), encoding="utf-8")


def load_lora(net, path: pathlib.Path) -> None:
    state = load_file(path)
    missing = set(lora_state(net)) - set(state)
    unexpected = set(state) - set(lora_state(net))
    if missing or unexpected:
        raise ValueError(f"adapter does not match the model: {len(missing)} missing, {len(unexpected)} unexpected tensors")
    net.load_state_dict(state, strict=False)


def merge_lora(net) -> None:
    """Folds every adapter into its base weight, leaving a plain model (for export to Rust)."""
    for name, mod in list(net.named_modules()):
        if isinstance(mod, LoRALinear):
            parent, child = name.rsplit(".", 1)
            setattr(net.get_submodule(parent), child, mod.merged())
