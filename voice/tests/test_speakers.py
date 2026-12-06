import numpy as np

from speculos_voice.pipeline import pcm16_to_float, tidy
from speculos_voice.speakers import SpeakerRegistry


def voice(seed: int, dim: int = 64) -> np.ndarray:
    return np.random.default_rng(seed).normal(size=dim)


def utterance(base: np.ndarray, seed: int, noise: float = 0.3) -> np.ndarray:
    return base + noise * np.random.default_rng(1000 + seed).normal(size=base.shape)


def test_clusters_voices_in_order():
    reg = SpeakerRegistry(threshold=0.6)
    a, b, c = voice(1), voice(2), voice(3)
    order = [a, b, a, c, b, c, a]
    names = [reg.identify(utterance(v, i))[0] for i, v in enumerate(order)]
    assert names == ["Speaker 1", "Speaker 2", "Speaker 1", "Speaker 3", "Speaker 2", "Speaker 3", "Speaker 1"]


def test_enrolled_voice_is_recognised_by_name():
    reg = SpeakerRegistry()
    ana = voice(7)
    reg.enroll("Ana", utterance(ana, 0), source="ana-laptop")
    assert reg.identify(utterance(ana, 1), source="room")[0] == "Ana"
    assert reg.identify(utterance(voice(8), 2))[0] == "Speaker 1"


def test_enrolling_adopts_an_automatic_speaker():
    reg = SpeakerRegistry()
    ben = voice(9)
    assert reg.identify(utterance(ben, 0))[0] == "Speaker 1"
    reg.enroll("Ben", utterance(ben, 1))
    assert reg.names == ["Ben"]


def test_rename_merges():
    reg = SpeakerRegistry()
    v = voice(4)
    reg.enroll("Chen", utterance(v, 0))
    reg.identify(utterance(voice(5), 1))
    assert reg.rename("Speaker 1", "Dana")
    assert reg.rename("Dana", "Chen")
    assert sorted(reg.names) == ["Chen"]
    assert not reg.rename("nobody", "x")


def test_deterministic():
    def run():
        reg = SpeakerRegistry()
        return [reg.identify(utterance(voice(i % 3), i))[0] for i in range(12)]

    assert run() == run()


def test_helpers():
    assert tidy("HELLO WORLD") == "Hello world"
    assert tidy("the web app") == "The web app"
    pcm = np.array([0, 16384, -32768], dtype="<i2").tobytes()
    assert np.allclose(pcm16_to_float(pcm), [0, 0.5, -1.0])
