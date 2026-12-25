"""Write the two square-wave jingles of the Retro games."""
import math, struct, wave
from pathlib import Path

assets = Path(__file__).resolve().parents[1] / "assets"

for name, tones in [("pop", [580, 880]), ("clear", [440, 554, 659, 880, 1108])]:
    with wave.open(str(assets / "audio" / (name + ".wav")), "wb") as f:
        f.setparams((1, 2, 22050, 0, "NONE", "NONE"))
        for hz in tones:
            f.writeframes(b"".join(struct.pack("<h", int((1 if math.sin(i * hz * math.tau / 22050) > 0 else -1)
                                                         * 3300 * (1 - i / 2000))) for i in range(2000)))
