"""Model catalogue and downloader. Everything runs locally with sherpa-onnx."""

from __future__ import annotations

import os
import shutil
import sys
import tarfile
import tempfile
import urllib.request
from dataclasses import dataclass
from pathlib import Path

RELEASES = "https://github.com/k2-fsa/sherpa-onnx/releases/download"


@dataclass(frozen=True)
class AsrModel:
    name: str
    archive: str
    directory: str
    family: str
    size_mb: int
    notes: str


ASR_MODELS: dict[str, AsrModel] = {
    m.name: m
    for m in [
        AsrModel("moonshine-base", "asr-models/sherpa-onnx-moonshine-base-en-int8.tar.bz2", "sherpa-onnx-moonshine-base-en-int8", "moonshine", 250, "English, fast on CPU (default)"),
        AsrModel("moonshine-tiny", "asr-models/sherpa-onnx-moonshine-tiny-en-int8.tar.bz2", "sherpa-onnx-moonshine-tiny-en-int8", "moonshine", 120, "English, fastest"),
        AsrModel("whisper-base.en", "asr-models/sherpa-onnx-whisper-base.en.tar.bz2", "sherpa-onnx-whisper-base.en", "whisper", 210, "English Whisper base"),
        AsrModel("whisper-small", "asr-models/sherpa-onnx-whisper-small.tar.bz2", "sherpa-onnx-whisper-small", "whisper", 610, "Multilingual Whisper small"),
        AsrModel("parakeet-tdt-v2", "asr-models/sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8.tar.bz2", "sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8", "transducer", 480, "English, most accurate"),
    ]
}

VAD_FILE = "silero_vad.onnx"
VAD_URL = f"{RELEASES}/asr-models/silero_vad.onnx"

SPEAKER_MODELS = {
    "wespeaker-resnet34": "speaker-recongition-models/wespeaker_en_voxceleb_resnet34.onnx",
    "titanet-small": "speaker-recongition-models/nemo_en_titanet_small.onnx",
    "eres2net-base": "speaker-recongition-models/3dspeaker_speech_eres2net_base_sv_zh-cn_3dspeaker_16k.onnx",
}


def default_dir() -> Path:
    env = os.environ.get("SPECULOS_VOICE_MODELS")
    if env:
        return Path(env)
    return Path(os.environ.get("XDG_CACHE_HOME", Path.home() / ".cache")) / "speculos" / "models"


def _fetch(url: str, dest: Path) -> None:
    dest.parent.mkdir(parents=True, exist_ok=True)
    print(f"downloading {url}", file=sys.stderr)
    with urllib.request.urlopen(url) as r, tempfile.NamedTemporaryFile(delete=False, dir=dest.parent) as tmp:
        total = int(r.headers.get("content-length", 0))
        done = 0
        while chunk := r.read(1 << 20):
            tmp.write(chunk)
            done += len(chunk)
            if total:
                print(f"\r  {done >> 20} / {total >> 20} MB", end="", file=sys.stderr)
        print(file=sys.stderr)
    shutil.move(tmp.name, dest)


def ensure_vad(models: Path) -> Path:
    p = models / VAD_FILE
    if not p.exists():
        _fetch(VAD_URL, p)
    return p


def ensure_speaker(models: Path, name: str) -> Path:
    rel = SPEAKER_MODELS[name]
    p = models / Path(rel).name
    if not p.exists():
        _fetch(f"{RELEASES}/{rel}", p)
    return p


def ensure_asr(models: Path, name: str) -> Path:
    m = ASR_MODELS[name]
    d = models / m.directory
    if d.exists():
        return d
    archive = models / Path(m.archive).name
    _fetch(f"{RELEASES}/{m.archive}", archive)
    with tarfile.open(archive) as t:
        t.extractall(models, filter="data")
    archive.unlink()
    return d


def _pick(d: Path, *patterns: str) -> str:
    for pat in patterns:
        hits = sorted(d.glob(pat))
        if hits:
            return str(hits[0])
    raise FileNotFoundError(f"no file matching {patterns} in {d}")


def make_recognizer(models: Path, name: str, threads: int = 2):
    import sherpa_onnx

    m = ASR_MODELS[name]
    d = ensure_asr(models, name)
    if m.family == "moonshine":
        return sherpa_onnx.OfflineRecognizer.from_moonshine(
            preprocessor=_pick(d, "preprocess*.onnx"),
            encoder=_pick(d, "encode*.int8.onnx", "encode*.onnx"),
            uncached_decoder=_pick(d, "uncached_decode*.int8.onnx", "uncached_decode*.onnx"),
            cached_decoder=_pick(d, "cached_decode*.int8.onnx", "cached_decode*.onnx"),
            tokens=_pick(d, "tokens.txt"),
            num_threads=threads,
        )
    if m.family == "whisper":
        return sherpa_onnx.OfflineRecognizer.from_whisper(
            encoder=_pick(d, "*encoder.int8.onnx", "*encoder.onnx"),
            decoder=_pick(d, "*decoder.int8.onnx", "*decoder.onnx"),
            tokens=_pick(d, "*tokens.txt"),
            num_threads=threads,
        )
    return sherpa_onnx.OfflineRecognizer.from_transducer(
        encoder=_pick(d, "encoder*.onnx"),
        decoder=_pick(d, "decoder*.onnx"),
        joiner=_pick(d, "joiner*.onnx"),
        tokens=_pick(d, "tokens.txt"),
        model_type="nemo_transducer",
        num_threads=threads,
    )
