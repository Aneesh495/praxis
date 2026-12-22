"""Run the real verification harness with a controlled Cargo executable."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]


class CargoReceiptTest(unittest.TestCase):
    def run_harness(self, build_succeeds, noisy_receipt=False):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            binary = root / "praxis"
            binary.write_text(
                "#!/bin/sh\ncase \"$1\" in\n"
                "simulate) echo 'All Deterministic Simulation Tests Passed';;\n"
                "build) echo 'Artifact Synthesis Complete';;\n"
                "graph) echo 'PRAXIS BOOT & SERVICE TOPOLOGY DAG';;\n"
                "dashboard) echo 'PRAXIS CLUSTER CONTROL PLANE';;\n"
                "eval) case \"$2\" in\n"
                "*'x / y') echo 4;;\n"
                "*'f 19 23') echo 42;;\n"
                "*'u = 1'*) echo '{ u = 1; v = 2; }';;\n"
                "*stringLength*) echo 17;;\n"
                "*substring*) echo '\"praxis\"';;\n"
                "esac;;\n"
                "esac\n", encoding="utf-8",
            )
            binary.chmod(0o755)
            cargo = root / "cargo"
            artifact = {
                "reason": "compiler-artifact",
                "target": {"name": "praxis", "kind": ["bin"]},
                "executable": str(binary),
            }
            problem = {
                "reason": "compiler-message",
                "message": {"level": "error", "rendered": "error: fake source failed to compile\n"},
            }
            noise = []
            if noisy_receipt:
                noise = [
                    {**artifact, "target": {"name": "praxis", "kind": None}},
                    {**artifact, "executable": True},
                    {**artifact, "executable": 1.25},
                ]
            cargo.write_text(
                "#!" + sys.executable + "\n"
                "import sys\n"
                "if sys.argv[1] == 'build':\n"
                "    print('wrapper build banner')\n"
                f"    print({json.dumps(json.dumps(artifact if build_succeeds else problem))})\n"
                + "".join(f"    print({json.dumps(json.dumps(record))})\n" for record in noise)
                + f"    sys.exit({0 if build_succeeds else 9})\n",
                encoding="utf-8",
            )
            cargo.chmod(0o755)
            env = dict(os.environ, PATH=str(root) + os.pathsep + os.environ["PATH"])
            return subprocess.run(
                [sys.executable, str(ROOT / "tests/test_harness.py")],
                cwd=root, env=env, text=True, capture_output=True, timeout=10,
            )

    def test_non_json_wrapper_output_does_not_hide_successful_build(self):
        result = self.run_harness(True)
        self.assertEqual(result.returncode, 0, result.stderr + result.stdout)

    def test_malformed_receipts_do_not_override_the_real_binary(self):
        result = self.run_harness(True, noisy_receipt=True)
        self.assertEqual(result.returncode, 0, result.stderr + result.stdout)

    def test_failed_build_preserves_its_compiler_diagnostic(self):
        result = self.run_harness(False)
        self.assertEqual(result.returncode, 1)
        self.assertIn("error: fake source failed to compile", result.stdout)
        self.assertNotIn("Traceback", result.stderr)


if __name__ == "__main__":
    unittest.main()
