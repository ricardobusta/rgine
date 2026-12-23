"""Packaged browser playback acceptance for audio cue variation."""
import subprocess
import unittest

from project import ROOT


class BrowserAudio(unittest.TestCase):
    def test_m2_15_browser_audio_variation(self):
        subprocess.run(["node", "tools/test-audio-variation.mjs"], cwd=ROOT,
                       check=True, timeout=240)
