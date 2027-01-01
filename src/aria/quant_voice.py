"""Pack VoiceDesign before moving the model onto the GPU. No second checkpoint."""
import torch
from torch import nn


class PackedLinear(nn.Module):
    """Groupwise unsigned INT4, BF16 activations and scale/offset pairs."""

    def __init__(self, layer):
        super().__init__()
        self.in_features, self.out_features = layer.in_features, layer.out_features
        if layer.bias is not None or self.in_features % 128 or self.out_features % 16:
            raise ValueError("Unexpected VoiceDesign projection")
        rows = layer.weight.detach().to(device="cuda", dtype=torch.float32).reshape(-1, 64)
        lo, hi = rows.aminmax(dim=1, keepdim=True)
        scale = (hi-lo).clamp_min(1e-6) / 15
        codes = rows.sub_(lo).div_(scale).round_().clamp_(0, 15).byte().view(layer.weight.shape)
        packed = torch._convert_weight_to_int4pack((codes[:, ::2] << 4) | codes[:, 1::2], 8)
        params = torch.cat((scale, lo + 8*scale), 1)
        self.register_buffer("packed", packed)
        self.register_buffer("params", params.view(self.out_features, -1, 2).transpose(0, 1).contiguous().bfloat16())

    def forward(self, x):
        y = torch._weight_int4pack_mm(x.reshape(-1, self.in_features), self.packed, 64, self.params)
        return y.view(*x.shape[:-1], self.out_features)


class HostText(nn.Module):
    """Only the selected prompt rows are needed on CUDA, before graph replay."""
    def __init__(self, embedding):
        super().__init__()
        self.rows = embedding.weight.detach()

    def forward(self, ids):
        return nn.functional.embedding(ids.cpu(), self.rows).to(ids.device)


def load(path):
    from faster_qwen3_tts import FasterQwen3TTS
    from faster_qwen3_tts.predictor_graph import PredictorGraph
    from faster_qwen3_tts.talker_graph import TalkerGraph
    from qwen_tts import Qwen3TTSModel

    dtype, device = torch.bfloat16, "cuda:0"
    base = Qwen3TTSModel.from_pretrained(path, device_map="cpu", torch_dtype=dtype,
                                         attn_implementation="sdpa", local_files_only=True)
    talker = base.model.talker
    talker.model.text_embedding = HostText(talker.model.text_embedding)
    # Keep the first and last layers, acoustic predictor and codec in BF16.
    for block in list(talker.model.layers)[1:-1]:
        for parent in (block.mlp, block.self_attn):
            for name, layer in list(parent.named_children()):
                if isinstance(layer, nn.Linear) and layer.bias is None:
                    setattr(parent, name, PackedLinear(layer))
    torch.cuda.empty_cache()
    base.model.to(device)
    base.device = torch.device(device)
    codec = base.model.speech_tokenizer
    codec.model.to(device)
    codec.device = base.device
    cfg = base.model.config.talker_config
    predictor = talker.code_predictor
    pred = PredictorGraph(predictor, predictor.model.config, cfg.hidden_size,
                          device=device, dtype=dtype, do_sample=True, top_k=50, temperature=0.9)
    main = TalkerGraph(talker.model, cfg, device=device, dtype=dtype, max_seq_len=1024)
    return FasterQwen3TTS(base, pred, main, device=device, dtype=dtype, max_seq_len=1024)
