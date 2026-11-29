"""LoRA wrapping, adapter round trip and merge (training venv; skipped where torch is not installed)."""

import pathlib
import sys
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "training"))

try:
    import torch
    from scribe_train import vlm
except ImportError:
    raise unittest.SkipTest("needs the training environment (torch, transformers)")


class Block(torch.nn.Module):
    def __init__(self):
        super().__init__()
        self.q_proj, self.o_proj, self.other = torch.nn.Linear(8, 8), torch.nn.Linear(8, 8), torch.nn.Linear(8, 8)

    def forward(self, x):
        return self.other(self.o_proj(self.q_proj(x)))


class Tiny(torch.nn.Module):
    def __init__(self):
        super().__init__()
        self.model = torch.nn.Module()
        self.model.language_model = torch.nn.Sequential(Block(), Block())
        self.model.visual = Block()  # vision layers are never adapted

    def forward(self, x):
        return self.model.language_model(self.model.visual(x))


def randomize_b(net):
    for m in net.modules():
        if isinstance(m, vlm.LoRALinear):
            torch.nn.init.normal_(m.lora_b, std=0.1)


class LoRA(unittest.TestCase):
    def setUp(self):
        torch.manual_seed(0)
        self.x = torch.randn(3, 8)

    def test_wraps_only_language_projections_and_starts_as_identity(self):
        net = Tiny()
        before = net(self.x)
        trainable = vlm.add_lora(net, rank=2, alpha=4)
        wrapped = [n for n, m in net.named_modules() if isinstance(m, vlm.LoRALinear)]
        self.assertEqual(wrapped, ["model.language_model.0.q_proj", "model.language_model.0.o_proj",
                                   "model.language_model.1.q_proj", "model.language_model.1.o_proj"])
        self.assertEqual(trainable, 4 * (2 * 8 + 8 * 2))
        self.assertTrue(all(not p.requires_grad for n, p in net.named_parameters() if ".lora_" not in n))
        torch.testing.assert_close(net(self.x), before)  # B starts at zero

    def test_adapter_round_trip_and_merge_match(self):
        net = Tiny()
        vlm.add_lora(net, rank=2, alpha=4)
        randomize_b(net)
        expected = net(self.x)
        with tempfile.TemporaryDirectory() as d:
            vlm.save_lora(net, pathlib.Path(d), {"rank": 2, "alpha": 4})
            other = Tiny()
            for name, mod in net.named_modules():  # same frozen base weights
                if isinstance(mod, vlm.LoRALinear):
                    other.get_submodule(name).load_state_dict(mod.base.state_dict())
                elif isinstance(mod, torch.nn.Linear) and ".base" not in f".{name}":
                    other.get_submodule(name).load_state_dict(mod.state_dict())
            vlm.add_lora(other, rank=2, alpha=4)
            vlm.load_lora(other, pathlib.Path(d) / vlm.ADAPTER)
        torch.testing.assert_close(other(self.x), expected)
        vlm.merge_lora(other)
        self.assertFalse(any(isinstance(m, vlm.LoRALinear) for m in other.modules()))
        torch.testing.assert_close(other(self.x), expected, rtol=1e-5, atol=1e-5)

    def test_mismatched_adapter_is_rejected(self):
        net = Tiny()
        vlm.add_lora(net, rank=2, alpha=4)
        with tempfile.TemporaryDirectory() as d:
            vlm.save_lora(net, pathlib.Path(d), {})
            other = Tiny()
            vlm.add_lora(other, rank=3, alpha=4)
            with self.assertRaises(Exception):
                vlm.load_lora(other, pathlib.Path(d) / vlm.ADAPTER)


if __name__ == "__main__":
    unittest.main()
