"""Exercise the launcher against the real CLI without invoking a model."""

import os
import subprocess as sp
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import agent
from demo.handoff import validate_note


class Handoff(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.addCleanup(os.chdir, Path.cwd())
        os.chdir(temp.name)
        self.file = Path(".scratchpad/bug.md")
        agent.pad("init", self.file, "--task", "bug", "--objective", "Test replay.")

    def invoke(self, harness, answer, status=0):
        original = sp.run
        prompts = []

        def execute(cmd, **kwargs):
            if cmd[0] != harness:
                return original(cmd, **kwargs)
            prompts.append(kwargs["input"])
            return sp.CompletedProcess(cmd, status, answer)

        with patch.object(sp, "run", execute):
            agent.session(harness, "bug", "Check.")
        return prompts[0]

    def test_requires_an_agent_diagnosis_and_alternative(self):
        note = {
            "diagnosis": "PYTHONIOENCODING affects standard streams only.",
            "alternative": "Use an explicit decoder.",
            "state": "Still failing.",
        }
        validate_note(note)
        for key in ("diagnosis", "alternative"):
            with self.assertRaises(RuntimeError):
                validate_note({**note, key: " "})

    def test_cross_harness(self):
        for harness, marker in zip(
            agent.COMMANDS, ["Test replay.", "claude observed", "codex observed"]
        ):
            answer = f"SCRATCHPAD_STATE: {harness} observed\nSCRATCHPAD_NEXT: run tests"
            self.assertIn(marker, self.invoke(harness, answer))
        self.assertEqual(self.file.read_text().count("type: PLAN"), 3)

    def test_failure_is_observation_only(self):
        with self.assertRaises(ValueError):
            self.invoke("claude", "never store this", 1)
        original = self.file.read_text()
        self.assertIn("type: VER", original)
        self.assertIn("outcome: fail", original)
        self.assertNotIn("never store", original)
        self.assertNotIn("type: DE", original)
        with self.assertRaises(sp.CalledProcessError):
            agent.pad("append", "de", self.file, "--source", "runtime", body="A guess.")
        self.assertEqual(original, self.file.read_text())
        self.assertNotIn("DE-r01", agent.pad("replay", self.file))
        agent.pad(
            "append",
            "de",
            self.file,
            "--source",
            "human",
            "--evidence",
            "VER-r01-0001",
            body="Diagnosis: the environment variable changes standard streams only. Alternative: decode the child output directly.",
        )
        self.assertIn("Alternative:", agent.pad("replay", self.file))

    def test_refuse_incomplete_or_sensitive_notes(self):
        before = self.file.read_bytes()
        for value in [
            "missing",
            "SCRATCHPAD_STATE: secret\nSCRATCHPAD_NEXT: https://example.com",
        ]:
            with self.assertRaises(ValueError):
                self.invoke("pi", value)
        self.assertEqual(self.file.read_bytes(), before)

    def test_wrong_binding(self):
        with (
            patch.dict(os.environ, {"SCRATCHPAD_URL": "bound"}),
            self.assertRaises(ValueError),
        ):
            self.invoke("pi", "")
        with self.assertRaises(ValueError):
            agent.session("pi", "../bug", "check")


if __name__ == "__main__":
    unittest.main()
