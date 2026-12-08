import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest


BIN = Path(__file__).resolve().parents[1] / '.local/bin'


class ZbxUiTests(unittest.TestCase):
    def run_zb_o(self, arguments, cwd_files=()):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            branches = root / 'branches'
            branches.mkdir()
            (branches / 'ZBX-12345-7.0').mkdir()
            active = branches / 'ZBX-12345-8.0'
            active.mkdir()
            (branches / 'ZBX-12345-notes').mkdir()
            (branches / 'ZBX-99999-8.0').mkdir()

            for filename in cwd_files:
                (active / filename).write_text('')

            open_log = root / 'open_calls.jsonl'
            stub_bin = root / 'bin'
            stub_bin.mkdir()

            git_stub = stub_bin / 'git'
            git_stub.write_text(
                '#!/usr/bin/env bash\n'
                'if [[ "$*" == "rev-parse --show-toplevel" ]]; then\n'
                '  printf "%s\\n" "$ACTIVE_CHECKOUT"\n'
                '  exit 0\n'
                'fi\n'
                'exit 1\n'
            )
            git_stub.chmod(0o755)

            open_stub = stub_bin / 'open'
            open_stub.write_text(
                '#!/usr/bin/env python3\n'
                'import json, os, sys\n'
                'with open(os.environ["OPEN_LOG"], "a") as fh:\n'
                '    fh.write(json.dumps(sys.argv[1:]) + "\\n")\n'
            )
            open_stub.chmod(0o755)

            env = dict(
                os.environ,
                PATH=f'{stub_bin}:{BIN}:{os.environ["PATH"]}',
                ACTIVE_CHECKOUT=str(active),
                OPEN_LOG=str(open_log),
            )
            result = subprocess.run(
                ['bash', str(BIN / 'zb'), 'o', *arguments],
                cwd=active,
                env=env,
                capture_output=True,
                text=True,
            )
            calls = (
                [json.loads(line) for line in open_log.read_text().splitlines()]
                if open_log.exists()
                else []
            )
            return result, calls

    def test_default_opens_current_checkout(self):
        result, calls = self.run_zb_o([])
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(calls, [['http://localhost/branches/ZBX-12345-8.0/ui']])
        self.assertEqual(
            result.stdout,
            'Opening http://localhost/branches/ZBX-12345-8.0/ui\n',
        )

    def test_safari_flag_opens_current_checkout_in_safari(self):
        for flag in ('-s', '--safari'):
            with self.subTest(flag=flag):
                result, calls = self.run_zb_o([flag])
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(
                    calls,
                    [['-a', 'Safari', 'http://localhost/branches/ZBX-12345-8.0/ui']],
                )
                self.assertEqual(
                    result.stdout,
                    'Opening http://localhost/branches/ZBX-12345-8.0/ui in Safari\n',
                )

    def test_safari_with_all_flags_opens_all_ticket_checkouts_in_safari(self):
        expected_calls = [
            ['-a', 'Safari', 'http://localhost/branches/ZBX-12345-7.0/ui'],
            ['-a', 'Safari', 'http://localhost/branches/ZBX-12345-8.0/ui'],
        ]
        for args in (['-s', '-a'], ['-a', '-s'], ['-sa'], ['-as'], ['-s', '*']):
            with self.subTest(args=args):
                result, calls = self.run_zb_o(args)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(calls, expected_calls)

    def test_safari_with_unquoted_star_expansion(self):
        expected_calls = [
            ['-a', 'Safari', 'http://localhost/branches/ZBX-12345-7.0/ui'],
            ['-a', 'Safari', 'http://localhost/branches/ZBX-12345-8.0/ui'],
        ]
        for args in (['-s', 'a.txt', 'b.txt'], ['a.txt', '-s', 'b.txt'], ['a.txt', 'b.txt', '-s']):
            with self.subTest(args=args):
                result, calls = self.run_zb_o(args, cwd_files=('a.txt', 'b.txt'))
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(calls, expected_calls)

    def test_invalid_arguments_exit_2_without_opening(self):
        for args in (['-x'], ['-s', 'nonexistent'], ['-a', 'a.txt']):
            with self.subTest(args=args):
                result, calls = self.run_zb_o(args, cwd_files=('a.txt',))
                self.assertEqual(result.returncode, 2)
                self.assertEqual(calls, [])
                self.assertIn('Usage: zbx-ui [-s] [*|-a]', result.stderr)


if __name__ == '__main__':
    unittest.main()
