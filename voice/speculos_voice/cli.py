"""speculos-voice: local multi-speaker transcription for speculos.

    speculos-voice download                  # fetch default models (~300 MB)
    speculos-voice serve                     # WebSocket audio endpoint for browsers
    speculos-voice listen --speaker Ana      # a local microphone as a source
    speculos-voice transcribe a.wav b.wav    # files as concurrent sources (testing)
"""

from __future__ import annotations

import argparse
import asyncio
import logging
import sys
import wave
from pathlib import Path

import numpy as np

from . import models as M


def _engine(args):
    from .pipeline import Engine, EngineConfig

    cfg = EngineConfig(
        models_dir=Path(args.models),
        asr=args.asr,
        speaker_model=args.speaker_model,
        threads=args.threads,
        workers=args.workers,
        speaker_threshold=args.threshold,
    )
    return Engine(cfg)


def read_wav(path: str) -> np.ndarray:
    with wave.open(path) as w:
        if w.getsampwidth() != 2:
            raise SystemExit(f"{path}: only 16-bit PCM wav is supported")
        data = np.frombuffer(w.readframes(w.getnframes()), dtype="<i2").astype(np.float32) / 32768.0
        if w.getnchannels() > 1:
            data = data.reshape(-1, w.getnchannels()).mean(axis=1)
        rate = w.getframerate()
    if rate != 16000:
        n = int(len(data) * 16000 / rate)
        data = np.interp(np.linspace(0, len(data) - 1, n), np.arange(len(data)), data).astype(np.float32)
    return data


async def _transcribe(args) -> None:
    """Stream files in real time (or faster) as parallel sources."""
    from .pipeline import Source
    from .server import Forwarder

    engine = _engine(args)
    fwd = Forwarder(args.speculos)

    async def run(path: str, idx: int):
        speaker, name = path.split("=", 1) if "=" in path else ("", path)
        audio = read_wav(name)
        mode = "personal" if speaker else args.mode
        src = Source(engine, Path(name).stem if not speaker else f"{speaker}-mic", mode, speaker or None, fwd.send)
        chunk = 1600  # 100 ms
        pad = np.zeros(8000, dtype=np.float32)
        for i in range(0, len(audio), chunk):
            src.accept(audio[i : i + chunk])
            if args.realtime:
                await asyncio.sleep(0.1)
            else:
                await asyncio.sleep(0)
        src.accept(pad)
        src.flush()
        await src.drained()

    await asyncio.gather(*(run(p, i) for i, p in enumerate(args.files)))
    print("speakers:", engine.registry.snapshot(), file=sys.stderr)


async def _listen(args) -> None:
    try:
        import sounddevice as sd
    except ImportError:
        raise SystemExit("install the `mic` extra: pip install 'speculos-voice[mic]'")
    from .pipeline import Source
    from .server import Forwarder

    engine = _engine(args)
    fwd = Forwarder(args.speculos)
    loop = asyncio.get_running_loop()
    queues = []
    sources = []
    devices = args.device or [None]
    for i, dev in enumerate(devices):
        speaker = args.speaker[i] if i < len(args.speaker) else None
        mode = "personal" if speaker else "room"
        name = f"{speaker or 'room'}-mic" if dev is None else f"device-{dev}"
        q: asyncio.Queue = asyncio.Queue()
        queues.append(q)
        sources.append(Source(engine, name, mode, speaker, fwd.send))

        def cb(indata, frames, t, status, q=q):  # noqa: ARG001
            loop.call_soon_threadsafe(q.put_nowait, indata[:, 0].copy())

        sd.InputStream(device=dev, channels=1, samplerate=16000, dtype="float32", blocksize=1600, callback=cb).start()
        print(f"listening on {dev if dev is not None else 'default device'} as {speaker or 'room (diarized)'}", file=sys.stderr)

    async def pump(q, src):
        while True:
            src.accept(await q.get())

    await asyncio.gather(*(pump(q, s) for q, s in zip(queues, sources)))


def main(argv: list[str] | None = None) -> None:
    p = argparse.ArgumentParser(prog="speculos-voice", description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--models", default=str(M.default_dir()), help="model directory (env SPECULOS_VOICE_MODELS)")
    p.add_argument("--asr", default="moonshine-base", choices=sorted(M.ASR_MODELS), help="speech recognition model")
    p.add_argument("--speaker-model", default="wespeaker-resnet34", choices=sorted(M.SPEAKER_MODELS))
    p.add_argument("--threshold", type=float, default=0.6, help="speaker similarity threshold (0-1)")
    p.add_argument("--threads", type=int, default=2, help="threads per recognition")
    p.add_argument("--workers", type=int, default=4, help="utterances recognised in parallel")
    p.add_argument("--speculos", default="http://127.0.0.1:4321", help="speculos server to forward segments to ('' to disable)")
    p.add_argument("-v", "--verbose", action="store_true")
    sub = p.add_subparsers(dest="cmd", required=True)

    sub.add_parser("models", help="list available models")
    d = sub.add_parser("download", help="download the selected models")
    d.add_argument("--all-asr", action="store_true")

    s = sub.add_parser("serve", help="WebSocket audio endpoint")
    s.add_argument("--host", default="127.0.0.1")
    s.add_argument("--port", type=int, default=4322)

    l = sub.add_parser("listen", help="use local microphones as sources")
    l.add_argument("--device", type=int, action="append", help="input device index (repeat for several mics)")
    l.add_argument("--speaker", action="append", default=[], help="who uses the matching --device (omit for a diarized room mic)")

    t = sub.add_parser("transcribe", help="transcribe wav files as concurrent sources")
    t.add_argument("files", nargs="+", help="file.wav, or Name=file.wav to treat it as Name's personal mic")
    t.add_argument("--mode", default="room", choices=["room", "personal"])
    t.add_argument("--realtime", action="store_true", help="stream at real-time speed")

    args = p.parse_args(argv)
    logging.basicConfig(level=logging.DEBUG if args.verbose else logging.INFO, format="%(asctime)s %(message)s", datefmt="%H:%M:%S")
    models = Path(args.models)

    if args.cmd == "models":
        for m in M.ASR_MODELS.values():
            print(f"{m.name:18} {m.size_mb:5} MB  {m.notes}")
        print("speaker models:", ", ".join(M.SPEAKER_MODELS))
        return
    if args.cmd == "download":
        M.ensure_vad(models)
        M.ensure_speaker(models, args.speaker_model)
        for name in (M.ASR_MODELS if args.all_asr else [args.asr]):
            M.ensure_asr(models, name)
        print(f"models ready in {models}")
        return
    if args.cmd == "serve":
        from .server import Forwarder, serve

        engine = _engine(args)
        asyncio.run(serve(engine, args.host, args.port, Forwarder(args.speculos or None)))
    elif args.cmd == "listen":
        asyncio.run(_listen(args))
    elif args.cmd == "transcribe":
        args.speculos = args.speculos or None
        asyncio.run(_transcribe(args))


if __name__ == "__main__":
    main()
