import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest


BIN = Path(__file__).resolve().parents[1] / '.local/bin'


class TicketArgumentTests(unittest.TestCase):
    def run_worktree(self, argument, selection='7.4', cancel=False, issue_key='ZBX-25428',
                     issue_type='Problem report', current_branch=None):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            zbx_conf = root / 'zbx_conf'
            zbx_conf.write_text(
                'release_versions="7.0 7.4"\ndevelopment_versions="8.0"\n')
            (root / 'response.json').write_text(json.dumps({
                'total': 1,
                'issues': [{
                    'key': issue_key,
                    'fields': {
                        'summary': 'Test ticket',
                        'issuetype': {'name': issue_type},
                        'versions': [{'name': '6.0.1'}],
                        'fixVersions': [{'name': '7.0.2'}, {'name': '7.4.2'}],
                    },
                }],
            }))
            stubs = {
                'git': '''case "$*" in
  'rev-parse --show-toplevel') printf '%s\\n' "$TEST_DIR" ;;
  'branch --show-current') printf '%s\\n' "$CURRENT_BRANCH" ;;
  *'remote get-url origin') echo https://example.invalid/zbx/zabbix.git ;;
  'check-ref-format --branch '*) exit 0 ;;
  *'fetch origin '*) exit 42 ;;
  *) exit 1 ;;
esac
''',
                'security': 'echo test-token\n',
                'curl': 'printf "%s\\n" "$@" > "$TEST_DIR/request"\ncat "$TEST_DIR/response.json"\n',
                'fzf': '''printf '%s\\n' "$@" > "$TEST_DIR/prompt"
cat > "$TEST_DIR/options"
if [[ "$CANCEL" == true ]]; then exit 130; fi
printf '%s\\n' "$SELECTION"
''',
                'tmux': 'exit 0\n',
            }
            stub_bin = root / 'bin'
            stub_bin.mkdir()
            for name, body in stubs.items():
                script = stub_bin / name
                script.write_text('#!/usr/bin/env bash\n' + body)
                script.chmod(0o755)
            branch_value = f'{issue_key}-7.4' if current_branch is None else current_branch
            env = dict(os.environ, PATH=f'{stub_bin}:{BIN}:{os.environ["PATH"]}',
                       ZBX_CONF=str(zbx_conf), TEST_DIR=directory,
                       SELECTION=selection, CANCEL=str(cancel).lower(),
                       ISSUE_KEY=issue_key, CURRENT_BRANCH=branch_value)
            if argument is None:
                arguments = []
            elif isinstance(argument, str):
                arguments = [argument]
            else:
                arguments = list(argument)
            result = subprocess.run(['bash', str(BIN / 'zb'), 'w', *arguments],
                                    env=env, capture_output=True, text=True)
            logs = {name: (root / name).read_text() if (root / name).exists() else ''
                    for name in ['request', 'prompt', 'options']}
            return result, logs

    def test_ticket_skips_ticket_picker_and_uses_selected_version(self):
        result, logs = self.run_worktree('ZBX-25428')
        self.assertEqual(result.returncode, 42, result.stderr)
        self.assertIn('jql=key = ZBX-25428\n', logs['request'])
        self.assertIn('Fix Version/s> ', logs['prompt'])
        self.assertEqual(logs['options'], 'All\n7.0\n7.4\n')
        self.assertIn('Fetching origin/release/7.4...', result.stdout)

    def test_cancel_version_selection_exits_without_fetching(self):
        result, _ = self.run_worktree('ZBX-25428', cancel=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertNotIn('Fetching', result.stdout)

    def test_ticket_url_uses_ticket_version_picker(self):
        for suffix in ['', '/', '?focusedCommentId=123', '#comment-123', '/?foo=bar#comment-123']:
            with self.subTest(suffix=suffix):
                result, logs = self.run_worktree(
                    f'https://support.zabbix.com/browse/ZBX-28373{suffix}',
                    issue_key='ZBX-28373')
                self.assertEqual(result.returncode, 42, result.stderr)
                self.assertIn('jql=key = ZBX-28373\n', logs['request'])
                self.assertIn('Fix Version/s> ', logs['prompt'])
                self.assertIn('Fetching origin/release/7.4...', result.stdout)

    def test_invalid_ticket_url_is_rejected_before_jira_request(self):
        for path in ['ZBX-28373-extra', 'ZBX-28373/other', 'OTHER-123']:
            with self.subTest(path=path):
                result, logs = self.run_worktree(f'https://support.zabbix.com/browse/{path}')
                self.assertEqual(result.returncode, 1, result.stderr)
                self.assertIn('invalid Jira ticket URL:', result.stderr)
                self.assertEqual(logs['request'], '')

    def test_full_branch_bypasses_jira_and_version_picker(self):
        result, logs = self.run_worktree('ZBX-25428-7.0')
        self.assertEqual(result.returncode, 42, result.stderr)
        self.assertEqual(logs, {'request': '', 'prompt': '', 'options': ''})
        self.assertIn('Fetching origin/release/7.0...', result.stdout)

    def test_zbxnext_ticket_and_url_start_feature_from_master(self):
        for argument in ['ZBXNEXT-123', 'https://support.zabbix.com/browse/ZBXNEXT-123']:
            with self.subTest(argument=argument):
                result, logs = self.run_worktree(
                    argument, issue_key='ZBXNEXT-123', issue_type='New Feature')
                self.assertEqual(result.returncode, 42, result.stderr)
                self.assertIn('jql=key = ZBXNEXT-123\n', logs['request'])
                self.assertEqual(logs['prompt'], '')
                self.assertIn('Fetching origin/master...', result.stdout)

    def test_assigned_picker_queries_both_projects(self):
        result, logs = self.run_worktree(
            None, selection='ZBXNEXT-123', issue_key='ZBXNEXT-123', issue_type='New Feature')
        self.assertEqual(result.returncode, 42, result.stderr)
        self.assertIn('jql=project IN (ZBX, ZBXNEXT) AND assignee = currentUser()', logs['request'])
        self.assertIn('ZBXNEXT-123\tTest ticket', logs['options'])
        self.assertIn('Fetching origin/master...', result.stdout)

    def test_zbxnext_all_uses_current_ticket(self):
        result, logs = self.run_worktree('--all', issue_key='ZBXNEXT-123')
        self.assertEqual(result.returncode, 42, result.stderr)
        self.assertIn('jql=key = ZBXNEXT-123\n', logs['request'])
        self.assertEqual(logs['prompt'], '')

    def test_zbxnext_version_branch_bypasses_jira(self):
        result, logs = self.run_worktree('ZBXNEXT-123-7.0')
        self.assertEqual(result.returncode, 42, result.stderr)
        self.assertEqual(logs['request'], '')
        self.assertIn('Fetching origin/release/7.0...', result.stdout)

    def test_ticket_and_version_bypasses_jira_and_picker(self):
        cases = [
            (['ZBX-25428', '7.0'], 'Fetching origin/release/7.0...'),
            (['https://support.zabbix.com/browse/ZBX-25428', '7.0'], 'Fetching origin/release/7.0...'),
            (['-v', '7.0', 'ZBX-25428'], 'Fetching origin/release/7.0...'),
            (['ZBX-25428', '--version=8.0'], 'Fetching origin/master...'),
        ]
        for args, expected in cases:
            with self.subTest(args=args):
                result, logs = self.run_worktree(args)
                self.assertEqual(result.returncode, 42, result.stderr)
                self.assertEqual(logs, {'request': '', 'prompt': '', 'options': ''})
                self.assertIn(expected, result.stdout)

    def test_version_only_inside_ticket_branch_infers_ticket(self):
        for args in [['7.0'], ['-v', '7.0']]:
            with self.subTest(args=args):
                result, logs = self.run_worktree(args, current_branch='ZBX-25428-7.4')
                self.assertEqual(result.returncode, 42, result.stderr)
                self.assertEqual(logs, {'request': '', 'prompt': '', 'options': ''})
                self.assertIn('Fetching origin/release/7.0...', result.stdout)

    def test_version_only_outside_ticket_branch_picks_ticket_and_skips_version_picker(self):
        result, logs = self.run_worktree('7.0', selection='ZBX-25428', current_branch='master')
        self.assertEqual(result.returncode, 42, result.stderr)
        self.assertIn('jql=project IN (ZBX, ZBXNEXT) AND assignee = currentUser()', logs['request'])
        self.assertIn('Assigned Zabbix ticket> ', logs['prompt'])
        self.assertNotIn('Fix Version/s> ', logs['prompt'])
        self.assertIn('Fetching origin/release/7.0...', result.stdout)

    def test_invalid_version_or_combinations_are_rejected(self):
        cases = [
            (['ZBX-25428', '6.0'], 'unsupported version: 6.0'),
            (['-v', 'bad', 'ZBX-25428'], "invalid version 'bad'"),
            (['-a', '7.0'], 'cannot combine --all with a specific version or branch'),
            (['ZBX-25428-7.0', '7.4'], 'cannot combine a full branch name with a separate version'),
        ]
        for args, expected_err in cases:
            with self.subTest(args=args):
                result, logs = self.run_worktree(args)
                self.assertEqual(result.returncode, 1, result.stderr)
                self.assertIn(expected_err, result.stderr)
                self.assertEqual(logs['request'], '')


if __name__ == '__main__':
    unittest.main()
