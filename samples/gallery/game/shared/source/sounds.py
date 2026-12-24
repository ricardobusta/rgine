"""Rebuild the short sound effects shared by the gallery games."""
import math
from pathlib import Path
import random
import struct
import wave

RATE = 22050
rng = random.Random(9)
OUTPUT = Path(__file__).resolve().parents[1] / "assets/audio"


def save(name, seconds, voice, level=.32):
    """Write a mono sound. `voice(t)` returns a value from -1 to 1 for a time in seconds."""
    count = int(seconds * RATE)
    data = bytearray()
    for i in range(count):
        fade = min(1, (count - i) / (RATE * .02), i / (RATE * .002))
        data += struct.pack("<h", int(max(-1, min(1, voice(i / RATE) * fade)) * level * 32767))
    with wave.open(str(OUTPUT / f"{name}.wav"), "wb") as file:
        file.setparams((1, 2, RATE, 0, "NONE", "NONE"))
        file.writeframes(data)


def sweep(start, end, seconds, decay):
    """A tone that slides from one pitch to another."""
    def voice(t):
        phase = start * t + (end - start) * t * t / (2 * seconds)
        return math.sin(math.tau * phase) * math.exp(-t * decay)
    return voice


def bell(notes, gap, decay):
    """Soft bells that start one after the other."""
    def voice(t):
        total = 0
        for i, hz in enumerate(notes):
            u = t - i * gap
            if u > 0:
                total += (math.sin(math.tau * hz * u) + .3 * math.sin(math.tau * hz * 2.76 * u) * math.exp(-u * 9)) * math.exp(-u * decay)
        return total * .6
    return voice


def knock(hz, decay, noise):
    """A dull hit with a little noise."""
    return lambda t: (math.sin(math.tau * hz * t) * math.exp(-t * decay) + rng.uniform(-1, 1) * noise * math.exp(-t * decay * 2.2))


if __name__ == "__main__":
    OUTPUT.mkdir(parents=True, exist_ok=True)
    save("hop", .16, sweep(300, 620, .16, 9), .22)
    save("boing", .34, sweep(180, 760, .34, 6), .3)
    save("oops", .4, sweep(420, 120, .4, 5))
    save("coin", .32, bell([988, 1319], .06, 11), .24)
    save("light", .9, bell([523, 659, 784, 1047], .08, 4), .26)
    save("shot", .22, knock(150, 26, .8), .4)
    save("wood", .2, knock(310, 34, .35), .4)
    save("splat", .28, lambda t: sweep(520, 90, .28, 10)(t) * .7 + rng.uniform(-1, 1) * .35 * math.exp(-t * 18), .36)
    save("turn", .24, knock(220, 18, .2), .3)
    save("blast", .42, lambda t: rng.uniform(-1, 1) * math.exp(-t * 11) + sweep(160, 50, .42, 9)(t) * .8, .42)
    save("zap", .26, lambda t: sweep(1100, 240, .26, 9)(t) * .7 + sweep(560, 130, .26, 12)(t) * .4, .3)
    save("boom", .6, lambda t: rng.uniform(-1, 1) * .7 * math.exp(-t * 7) + sweep(120, 32, .6, 5)(t), .42)
    save("door", .7, lambda t: math.sin(math.tau * 62 * t) * .7 * math.exp(-t * 2) + rng.uniform(-1, 1) * .25 * math.exp(-t * 5), .36)
    save("horn", .5, lambda t: sum(math.copysign(.3, math.sin(math.tau * hz * t)) for hz in (349, 440)) * (.2 if .16 < t < .24 else 1), .2)
    save("whistle", .3, lambda t: math.sin(math.tau * 2300 * t + 5 * math.sin(math.tau * 38 * t)) * math.exp(-t * 5), .14)
    save("siren", 1.2, lambda t: math.sin(math.tau * (760 if t % .6 < .3 else 570) * t) * .8, .16)
    save("water", .5, lambda t: rng.uniform(-1, 1) * .5 * math.exp(-t * 5) + math.sin(math.tau * (520 + 240 * math.sin(t * 60)) * t) * .35 * math.exp(-t * 7), .2)
    save("caw", .42, lambda t: (math.copysign(.5, math.sin(math.tau * (620 - 240 * t) * t)) + rng.uniform(-.4, .4)) * (0 if .18 < t < .23 else 1) * math.exp(-t * 3), .16)
