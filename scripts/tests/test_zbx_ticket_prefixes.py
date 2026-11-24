import os
from pathlib import Path
import subprocess
import tempfile
import unittest


BIN = Path(__file__).resolve().parents[1] / '.local/bin'


class TicketPrefixTests(unittest.TestCase):
    def run_command(self, command, branch):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            stubs = {
                'git': '''
printf '%s\\n' "$*" >> "$TEST_DIR/log"
case "$*" in
  'rev-parse --show-toplevel') echo "$TEST_DIR" ;;
  *'branch --show-current') echo "$BRANCH" ;;
  *'worktree list --porcelain -z')
    printf 'worktree %s\\0branch refs/heads/%s\\0\\0' "$TEST_DIR" "$BRANCH"
    printf 'worktree %s/other\\0branch refs/heads/ZBX-123-7.4\\0\\0' "$TEST_DIR"
    ;;
esac
''',
                'open': 'printf "open %s\\n" "$*" >> "$TEST_DIR/log"\n',
            }
            for name, body in stubs.items():
                script = root / name
                script.write_text('#!/usr/bin/env bash\n' + body)
                script.chmod(0o755)
            result = subprocess.run(
                ['bash', str(BIN / command[0]), *command[1:]], capture_output=True, text=True,
                env=dict(os.environ, PATH=f'{root}:{os.environ["PATH"]}',
                         TEST_DIR=directory, BRANCH=branch, ZBX_JIRA_URL='https://jira.invalid'))
            return result, (root / 'log').read_text()

    def test_jira_opens_both_ticket_prefixes(self):
        for ticket in ['ZBX-123', 'ZBXNEXT-123']:
            with self.subTest(ticket=ticket):
                result, log = self.run_command(['zb', 'jira'], f'feature/{ticket}-7.4')
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertIn(f'open https://jira.invalid/browse/{ticket}\n', log)

    def test_git_zbxnext_selectors_do_not_select_same_number_in_zbx(self):
        for selector in [['--all'], ['ZBXNEXT-123'], ['feature/ZBXNEXT-123-7.4']]:
            with self.subTest(selector=selector):
                result, log = self.run_command(
                    ['zbx-git', 'push', *selector], 'feature/ZBXNEXT-123-7.4')
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertIn('push --set-upstream origin feature/ZBXNEXT-123-7.4:', log)
                self.assertNotIn('push --set-upstream origin ZBX-123-7.4:', log)

    def test_git_rebase_infers_version_for_both_prefixes(self):
        for ticket in ['ZBX-123', 'ZBXNEXT-123']:
            for version, target in [('7.4', 'release/7.4'), ('8.0', 'master')]:
                with self.subTest(ticket=ticket, version=version):
                    result, log = self.run_command(
                        ['zbx-git', 'rebase'], f'feature/{ticket}-{version}')
                    self.assertEqual(result.returncode, 0, result.stderr)
                    self.assertIn(f'rebase refs/remotes/origin/{target}\n', log)


if __name__ == '__main__':
    unittest.main()
