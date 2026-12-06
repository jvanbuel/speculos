"""Online speaker identification.

Every utterance yields a voice embedding. The registry keeps one centroid per
speaker and assigns each new embedding to the closest centroid by cosine
similarity, or opens a new speaker ("Speaker 3") when nobody is close enough.

People who join with their own microphone are *enrolled*: their utterances
train a centroid under their real name, so the room microphone can recognise
them later. The registry is shared by all audio sources and is deterministic
for a given order of utterances.
"""

from __future__ import annotations

import threading
from dataclasses import dataclass, field

import numpy as np


def _unit(v: np.ndarray) -> np.ndarray:
    v = np.asarray(v, dtype=np.float32).reshape(-1)
    n = float(np.linalg.norm(v))
    return v / n if n > 0 else v


@dataclass
class Speaker:
    name: str
    centroid: np.ndarray
    count: int = 1
    enrolled: bool = False
    sources: set[str] = field(default_factory=set)


class SpeakerRegistry:
    def __init__(self, threshold: float = 0.6, max_speakers: int = 32, max_weight: int = 50):
        """
        threshold: minimum cosine similarity to match an existing speaker.
        max_weight: cap on how many utterances a centroid remembers, so it can
            follow a voice that drifts (different mic, tiredness).
        """
        self.threshold = threshold
        self.max_speakers = max_speakers
        self.max_weight = max_weight
        self._speakers: list[Speaker] = []
        self._auto = 0
        self._lock = threading.Lock()

    @property
    def names(self) -> list[str]:
        with self._lock:
            return [s.name for s in self._speakers]

    def _find(self, name: str) -> Speaker | None:
        return next((s for s in self._speakers if s.name == name), None)

    def _update(self, s: Speaker, e: np.ndarray) -> None:
        w = min(s.count, self.max_weight)
        s.centroid = _unit(s.centroid * w + e)
        s.count += 1

    def _best(self, e: np.ndarray) -> tuple[Speaker | None, float]:
        best, score = None, -1.0
        for s in self._speakers:
            sim = float(np.dot(s.centroid, e))
            if sim > score:
                best, score = s, sim
        return best, score

    def enroll(self, name: str, embedding, source: str = "") -> None:
        """Teach the registry that this voice belongs to `name`."""
        e = _unit(embedding)
        with self._lock:
            s = self._find(name)
            if s is None:
                # An automatic speaker with this voice may already exist: adopt it.
                best, score = self._best(e)
                if best is not None and not best.enrolled and score >= self.threshold:
                    best.name, best.enrolled = name, True
                    self._update(best, e)
                    best.sources.add(source)
                    return
                self._speakers.append(Speaker(name, e, enrolled=True, sources={source}))
            else:
                s.enrolled = True
                self._update(s, e)
                s.sources.add(source)

    def identify(self, embedding, source: str = "") -> tuple[str, float]:
        """Name the speaker of an utterance, creating a new speaker if needed."""
        e = _unit(embedding)
        with self._lock:
            best, score = self._best(e)
            if best is not None and (score >= self.threshold or len(self._speakers) >= self.max_speakers):
                self._update(best, e)
                best.sources.add(source)
                return best.name, score
            self._auto += 1
            name = f"Speaker {self._auto}"
            while self._find(name):
                self._auto += 1
                name = f"Speaker {self._auto}"
            self._speakers.append(Speaker(name, e, sources={source}))
            return name, 1.0

    def rename(self, old: str, new: str) -> bool:
        """Give an automatic speaker a real name (merging if `new` exists)."""
        with self._lock:
            s = self._find(old)
            if s is None:
                return False
            target = self._find(new)
            if target is not None and target is not s:
                total = target.count + s.count
                target.centroid = _unit(target.centroid * target.count + s.centroid * s.count)
                target.count = total
                target.sources |= s.sources
                self._speakers.remove(s)
            else:
                s.name = new
            (target or s).enrolled = True
            return True

    def snapshot(self) -> list[dict]:
        with self._lock:
            return [{"name": s.name, "utterances": s.count, "enrolled": s.enrolled} for s in self._speakers]
