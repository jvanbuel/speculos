"""Speech pipeline: one Source per audio stream, one shared Engine.

    audio frames ─▶ VAD (per source) ─▶ utterance ─▶ thread pool:
                                                     ├─ speech recognizer ─▶ text
                                                     └─ speaker embedding ─▶ registry ─▶ who
                                                                                  │
                                                       Segment(source, speaker, text) ─▶ sinks

Each source has its own voice activity detector, so several people talking at
the same time into their own microphones are segmented independently and
their utterances are recognised in parallel on the thread pool.
"""

from __future__ import annotations

import asyncio
import time
from concurrent.futures import ThreadPoolExecutor
from dataclasses import asdict, dataclass
from pathlib import Path
from typing import Awaitable, Callable

import numpy as np

from . import models as M
from .speakers import SpeakerRegistry

SAMPLE_RATE = 16000
MIN_ENROLL_SECONDS = 1.2
MIN_IDENTIFY_SECONDS = 0.6


@dataclass
class Segment:
    source: str
    speaker: str
    text: str
    start: float
    end: float
    confidence: float = 1.0

    def to_json(self) -> dict:
        return asdict(self)


Sink = Callable[[Segment], Awaitable[None]]


@dataclass
class EngineConfig:
    models_dir: Path
    asr: str = "moonshine-base"
    speaker_model: str = "wespeaker-resnet34"
    threads: int = 2
    workers: int = 4
    speaker_threshold: float = 0.6
    min_silence: float = 0.35
    max_utterance: float = 15.0


class Engine:
    """Models shared by every source. Recognition runs on a thread pool."""

    def __init__(self, cfg: EngineConfig):
        import sherpa_onnx

        self.cfg = cfg
        self.vad_model = str(M.ensure_vad(cfg.models_dir))
        self.recognizer = M.make_recognizer(cfg.models_dir, cfg.asr, cfg.threads)
        spk = M.ensure_speaker(cfg.models_dir, cfg.speaker_model)
        self.extractor = sherpa_onnx.SpeakerEmbeddingExtractor(
            sherpa_onnx.SpeakerEmbeddingExtractorConfig(model=str(spk), num_threads=1, provider="cpu")
        )
        self.registry = SpeakerRegistry(threshold=cfg.speaker_threshold)
        self.pool = ThreadPoolExecutor(max_workers=cfg.workers, thread_name_prefix="asr")

    def new_vad(self):
        import sherpa_onnx

        c = sherpa_onnx.VadModelConfig()
        c.silero_vad.model = self.vad_model
        c.silero_vad.threshold = 0.5
        c.silero_vad.min_silence_duration = self.cfg.min_silence
        c.silero_vad.min_speech_duration = 0.25
        c.silero_vad.max_speech_duration = self.cfg.max_utterance
        c.sample_rate = SAMPLE_RATE
        return sherpa_onnx.VoiceActivityDetector(c, buffer_size_in_seconds=60), c.silero_vad.window_size

    def transcribe(self, samples: np.ndarray) -> str:
        s = self.recognizer.create_stream()
        s.accept_waveform(SAMPLE_RATE, samples)
        self.recognizer.decode_stream(s)
        return s.result.text.strip()

    def embed(self, samples: np.ndarray) -> np.ndarray:
        s = self.extractor.create_stream()
        s.accept_waveform(sample_rate=SAMPLE_RATE, waveform=samples)
        s.input_finished()
        return np.array(self.extractor.compute(s), dtype=np.float32)


def tidy(text: str) -> str:
    """Models emit ALL CAPS or lowercase depending on training data."""
    t = text.strip()
    if t.isupper():
        t = t.lower()
    return t[:1].upper() + t[1:] if t else t


class Source:
    """One audio stream: a browser tab, a microphone, a file.

    mode="personal": the stream is one known person (``speaker``); their voice
        is enrolled so other sources can recognise them.
    mode="room": many people share the stream; each utterance is attributed by
        voice.
    """

    def __init__(self, engine: Engine, name: str, mode: str, speaker: str | None, sink: Sink):
        self.engine = engine
        self.name = name
        self.mode = mode
        self.speaker = speaker or name
        self.sink = sink
        self.vad, self.window = engine.new_vad()
        self.buffer = np.zeros(0, dtype=np.float32)
        self.offset = 0.0  # seconds of audio received
        self.t0 = time.time()
        self.pending: set[asyncio.Future] = set()

    def accept(self, samples: np.ndarray) -> None:
        """Feed float32 mono 16 kHz samples."""
        self.buffer = np.concatenate([self.buffer, samples.astype(np.float32)])
        self.offset += len(samples) / SAMPLE_RATE
        n = len(self.buffer) // self.window * self.window
        for i in range(0, n, self.window):
            self.vad.accept_waveform(self.buffer[i : i + self.window])
        self.buffer = self.buffer[n:]
        self._drain()

    def flush(self) -> None:
        self.vad.flush()
        self._drain()

    def _drain(self) -> None:
        loop = asyncio.get_running_loop()
        while not self.vad.empty():
            seg = self.vad.front
            samples = np.array(seg.samples, dtype=np.float32)
            start = seg.start / SAMPLE_RATE
            self.vad.pop()
            fut = loop.run_in_executor(self.engine.pool, self._process, samples, start)
            task = asyncio.ensure_future(self._deliver(fut))
            self.pending.add(task)
            task.add_done_callback(self.pending.discard)

    def _process(self, samples: np.ndarray, start: float) -> Segment | None:
        text = tidy(self.engine.transcribe(samples))
        if not text:
            return None
        duration = len(samples) / SAMPLE_RATE
        speaker, conf = self.speaker, 1.0
        if self.mode == "room":
            if duration >= MIN_IDENTIFY_SECONDS:
                speaker, conf = self.engine.registry.identify(self.engine.embed(samples), self.name)
            else:
                speaker, conf = "Unknown", 0.0
        elif duration >= MIN_ENROLL_SECONDS:
            self.engine.registry.enroll(self.speaker, self.engine.embed(samples), self.name)
        return Segment(self.name, speaker, text, round(start, 2), round(start + duration, 2), round(conf, 3))

    async def _deliver(self, fut) -> None:
        seg = await fut
        if seg is not None:
            await self.sink(seg)

    async def drained(self) -> None:
        while self.pending:
            await asyncio.gather(*list(self.pending), return_exceptions=True)


def pcm16_to_float(data: bytes) -> np.ndarray:
    return np.frombuffer(data, dtype="<i2").astype(np.float32) / 32768.0
