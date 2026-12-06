"""WebSocket endpoint for audio, and forwarding of segments to speculos.

Browsers (or `speculos-voice listen`) connect to

    ws://host:4322/listen?name=Ana&mode=personal
    ws://host:4322/listen?name=Meeting%20room&mode=room

and send binary frames of 16 kHz mono PCM16. Text frames are control messages:
``{"type": "rename", "from": "Speaker 2", "to": "Ben"}`` and
``{"type": "flush"}``. The server answers with JSON ``segment`` messages
(live captions for that client) and forwards every segment to the speculos
server's ``/api/transcript``.
"""

from __future__ import annotations

import asyncio
import json
import logging
import urllib.request
from urllib.parse import parse_qs, urlparse

from .pipeline import Engine, Segment, Source, pcm16_to_float

log = logging.getLogger("speculos.voice")


class Forwarder:
    """Posts segments to the speculos server without blocking the audio path."""

    def __init__(self, url: str | None):
        self.url = url.rstrip("/") + "/api/transcript" if url else None

    def _post(self, seg: Segment) -> None:
        body = json.dumps(seg.to_json()).encode()
        req = urllib.request.Request(self.url, data=body, headers={"content-type": "application/json"}, method="POST")
        try:
            urllib.request.urlopen(req, timeout=5).read()
        except Exception as e:  # noqa: BLE001 - keep transcribing if speculos is down
            log.warning("cannot forward segment to %s: %s", self.url, e)

    async def send(self, seg: Segment) -> None:
        log.info("[%s] %s: %s", seg.source, seg.speaker, seg.text)
        if self.url:
            await asyncio.get_running_loop().run_in_executor(None, self._post, seg)


async def serve(engine: Engine, host: str, port: int, forward: Forwarder) -> None:
    from websockets.asyncio.server import serve as ws_serve

    counter = 0

    async def handler(ws):
        nonlocal counter
        url = urlparse(ws.request.path)
        if url.path.rstrip("/") not in ("/listen", ""):
            await ws.close(code=4404, reason="use /listen")
            return
        q = {k: v[0] for k, v in parse_qs(url.query).items()}
        counter += 1
        name = q.get("name") or f"guest-{counter}"
        mode = q.get("mode", "personal")
        source_name = q.get("source") or name

        async def sink(seg: Segment) -> None:
            await forward.send(seg)
            try:
                await ws.send(json.dumps({"type": "segment", **seg.to_json()}))
            except Exception:  # noqa: BLE001 - client went away
                pass

        src = Source(engine, source_name, mode, None if mode == "room" else name, sink)
        log.info("source connected: %s (%s)", source_name, mode)
        await ws.send(json.dumps({"type": "ready", "source": source_name, "mode": mode, "speakers": engine.registry.snapshot()}))
        try:
            async for msg in ws:
                if isinstance(msg, bytes):
                    src.accept(pcm16_to_float(msg))
                    continue
                ctl = json.loads(msg)
                if ctl.get("type") == "rename":
                    ok = engine.registry.rename(ctl["from"], ctl["to"])
                    await ws.send(json.dumps({"type": "speakers", "ok": ok, "speakers": engine.registry.snapshot()}))
                elif ctl.get("type") == "flush":
                    src.flush()
                    await src.drained()
                    await ws.send(json.dumps({"type": "flushed"}))
        finally:
            src.flush()
            await src.drained()
            log.info("source disconnected: %s", source_name)

    async with ws_serve(handler, host, port, max_size=2**22):
        log.info("voice service listening on ws://%s:%d/listen", host, port)
        await asyncio.Future()
