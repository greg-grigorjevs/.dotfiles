import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest


SCRIPT = Path(__file__).resolve().parents[2] / 'bin/zbx-pr'
CHANGELOG_SCRIPT = SCRIPT.with_name('zbx-changelog')
ZB_SCRIPT = SCRIPT.with_name('zb')
FUNCTIONS = SCRIPT.read_text().split("\nmode='current'", 1)[0]


class ResolveTicketTests(unittest.TestCase):
    def run_resolution(self, status='In Progress', transitions=None, post_status=204,
                       lookup_status=200):
        if transitions is None:
            transitions = [{'id': '5', 'name': 'Resolve Issue', 'to': {'name': 'Resolved'}}]
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / 'issue.json').write_text(json.dumps({'fields': {'status': {'name': status}}}))
            (root / 'transitions.json').write_text(json.dumps({'transitions': transitions}))
            env = dict(os.environ, TEST_DIR=directory, POST_STATUS=str(post_status),
                       LOOKUP_STATUS=str(lookup_status))
            result = subprocess.run(['bash', '-c', FUNCTIONS + r'''
tmp_dir=$TEST_DIR
jira_url=https://jira.invalid
ticket_key=ZBX-123
api_request() {
  printf '%s %s\n' "$2" "$3" >> "$tmp_dir/requests"
  case "$2 $3" in
    'GET https://jira.invalid/rest/api/2/issue/ZBX-123?fields=status')
      cp "$tmp_dir/issue.json" "$5"
      printf '%s' "$LOOKUP_STATUS"
      ;;
    'GET https://jira.invalid/rest/api/2/issue/ZBX-123/transitions')
      cp "$tmp_dir/transitions.json" "$5"
      printf '200'
      ;;
    'POST https://jira.invalid/rest/api/2/issue/ZBX-123/transitions')
      cp "$4" "$tmp_dir/posted.json"
      printf '{}' > "$5"
      printf '%s' "$POST_STATUS"
      ;;
    *) return 1 ;;
  esac
}
resolve_jira_ticket
'''], env=env, capture_output=True, text=True)
            requests = (root / 'requests').read_text().splitlines()
            posted = json.loads((root / 'posted.json').read_text()) if (root / 'posted.json').exists() else None
            return result, requests, posted

    def test_resolves_using_destination_status_not_transition_name(self):
        result, requests, posted = self.run_resolution()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(posted, {'transition': {'id': '5'}})
        self.assertEqual(len(requests), 3)

    def test_already_resolved_is_not_transitioned_again(self):
        result, requests, posted = self.run_resolution(status='Resolved')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(len(requests), 1)
        self.assertIsNone(posted)

    def test_missing_transition_fails_without_posting(self):
        result, _, posted = self.run_resolution(transitions=[
            {'id': '6', 'name': 'Resolved', 'to': {'name': 'Closed'}},
        ])
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('no transition to Resolved', result.stderr)
        self.assertIsNone(posted)

    def test_failed_transition_is_reported(self):
        result, _, _ = self.run_resolution(post_status=400)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('HTTP 400', result.stderr)

    def test_failed_status_lookup_does_not_transition(self):
        result, requests, posted = self.run_resolution(lookup_status=403)
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(len(requests), 1)
        self.assertIsNone(posted)


class AssignTicketTests(unittest.TestCase):
    def run_assignment(self, reviewer='HunterCRS', http_status=204, network_failure=False):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            env = dict(os.environ, TEST_DIR=directory, REVIEWER=reviewer,
                       HTTP_STATUS=str(http_status),
                       NETWORK_FAILURE=str(int(network_failure)))
            result = subprocess.run(['bash', '-c', FUNCTIONS + r'''
tmp_dir=$TEST_DIR
jira_url=https://jira.invalid
ticket_key=ZBX-123
reviewer_name=$REVIEWER
api_request() {
  printf '%s %s\n' "$2" "$3" > "$tmp_dir/request"
  cp "$4" "$tmp_dir/payload.json"
  printf '{}' > "$5"
  if (( NETWORK_FAILURE )); then
    return 1
  fi
  printf '%s' "$HTTP_STATUS"
}
assign_jira_ticket
'''], env=env, capture_output=True, text=True)
            return (result, (root / 'request').read_text().strip(),
                    json.loads((root / 'payload.json').read_text()))

    def test_assigns_default_and_custom_reviewers(self):
        for reviewer in ['HunterCRS', 'another.reviewer']:
            with self.subTest(reviewer=reviewer):
                result, request, payload = self.run_assignment(reviewer=reviewer)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(request, 'PUT https://jira.invalid/rest/api/2/issue/ZBX-123/assignee')
                self.assertEqual(payload, {'name': reviewer})

    def test_failed_assignment_is_reported(self):
        result, _, _ = self.run_assignment(http_status=400)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('HTTP 400', result.stderr)

    def test_network_failure_is_reported(self):
        result, _, _ = self.run_assignment(network_failure=True)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('could not assign Jira ticket', result.stderr)


class TranslationCommentTests(unittest.TestCase):
    def run_translation_comment(self, existing_comments):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / 'comments.json').write_text(json.dumps({
                'comments': existing_comments,
                'total': len(existing_comments),
            }))
            env = dict(os.environ, TEST_DIR=directory)
            result = subprocess.run(['bash', '-c', FUNCTIONS + r'''
tmp_dir=$TEST_DIR
jira_url=https://jira.invalid
ticket_key=ZBX-123
api_request() {
  printf '%s %s\n' "$2" "$3" >> "$tmp_dir/requests"
  case "$2 $3" in
    'GET https://jira.invalid/rest/api/2/issue/ZBX-123/comment?startAt=0&maxResults=100')
      cp "$tmp_dir/comments.json" "$5"
      printf '200'
      ;;
    'POST https://jira.invalid/rest/api/2/issue/ZBX-123/comment')
      cp "$4" "$tmp_dir/posted.json"
      printf '{}' > "$5"
      printf '201'
      ;;
    *) return 1 ;;
  esac
}
add_translation_comment_if_needed
'''], env=env, capture_output=True, text=True)
            requests = (root / 'requests').read_text().splitlines()
            posted = json.loads((root / 'posted.json').read_text()) if (root / 'posted.json').exists() else None
            return result, requests, posted

    def test_posts_bold_translation_comment_when_missing(self):
        result, requests, posted = self.run_translation_comment([])
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(requests, [
            'GET https://jira.invalid/rest/api/2/issue/ZBX-123/comment?startAt=0&maxResults=100',
            'POST https://jira.invalid/rest/api/2/issue/ZBX-123/comment',
        ])
        self.assertEqual(posted, {
            'body': '*(1)* No translation string changes',
            'visibility': {'type': 'role', 'value': 'Developers'},
        })

    def test_skips_posting_when_bold_or_legacy_comment_exists(self):
        for body in ['*(1)* No translation string changes', '(1) No translation string changes']:
            with self.subTest(body=body):
                result, requests, posted = self.run_translation_comment([{'body': body}])
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(requests, [
                    'GET https://jira.invalid/rest/api/2/issue/ZBX-123/comment?startAt=0&maxResults=100',
                ])
                self.assertIsNone(posted)


class ChangelogTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.repo = self.root / 'repo'
        self.bin = self.root / 'bin'
        self.bin.mkdir()
        (self.bin / 'zbx-changelog').symlink_to(CHANGELOG_SCRIPT)
        self.git('init', '-q', '-b', 'ZBX-123-7.0', str(self.repo), cwd=self.root)
        self.git('config', 'user.name', 'Test')
        self.git('config', 'user.email', 'test@example.com')
        (self.repo / 'code').write_text('base\n')
        self.git('add', '.')
        self.git('commit', '-qm', 'Initial')
        self.git('branch', 'base')
        self.subject = '...G...... [ZBX-123] fixed dropdown selection'
        self.add_commit(self.subject, 'selection\n')
        self.entry = self.repo / 'ChangeLog.d/bugfix/ZBX-123'
        self.env = dict(os.environ, TEST_DIR=str(self.root),
                        PATH=str(self.bin) + os.pathsep + os.environ['PATH'])
        (self.bin / 'opencode').write_text('''#!/usr/bin/env python3
import json, os, pathlib, sys
root = pathlib.Path(os.environ['TEST_DIR'])
(root / 'invoked').write_text(json.dumps(sys.argv[1:]))
(root / 'input').write_text(pathlib.Path(sys.argv[sys.argv.index('--file') + 1]).read_text())
if os.environ.get('FAIL'):
    sys.exit(1)
print(json.dumps({'type': 'text', 'part': {'text': os.environ.get(
    'SUMMARY', '...G...... [ZBX-123] fixed dropdown selection and keyboard navigation')}}))
''')
        (self.bin / 'opencode').chmod(0o755)

    def git(self, *args, cwd=None):
        return subprocess.run(['git', *args], cwd=cwd or self.repo,
                              check=True, capture_output=True, text=True).stdout.strip()

    def add_commit(self, subject, contents):
        (self.repo / 'code').write_text(contents)
        self.git('add', 'code')
        self.git('commit', '-qm', subject)

    def run_changelog(self, **extra):
        return subprocess.run(['bash', str(ZB_SCRIPT), 'changelog', '--base', 'base'],
                              cwd=self.repo, env=dict(self.env, **extra),
                              capture_output=True, text=True)

    def test_single_commit_reused_and_changelog_committed(self):
        result = self.run_changelog()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.entry.read_text(), self.subject + ' (ggrigorjevs)\n')
        self.assertIn(self.entry.read_text(), result.stdout)
        self.assertEqual(self.git('show', 'HEAD:ChangeLog.d/bugfix/ZBX-123'),
                         self.subject + ' (ggrigorjevs)')
        self.assertFalse((self.root / 'invoked').exists())
        self.assertEqual(self.git('diff-tree', '--no-commit-id', '--name-only', '-r', 'HEAD'),
                         'ChangeLog.d/bugfix/ZBX-123')
        self.assertEqual(self.git('log', '-1', '--format=%s'),
                         '..F....... [ZBX-123] added bugfix changelog')

    def test_multiple_commits_use_only_messages_and_fast_model(self):
        self.add_commit('...G...... [ZBX-123] fixed keyboard navigation\n\n'
                        'Keep focus on the selected dropdown option.', 'keyboard\n')
        result = self.run_changelog()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.entry.read_text(),
                         '...G...... [ZBX-123] fixed dropdown selection and keyboard navigation (ggrigorjevs)\n')
        self.assertIn(self.entry.read_text(), result.stdout)
        attached = (self.root / 'input').read_text()
        self.assertIn(self.subject, attached)
        self.assertIn('fixed keyboard navigation', attached)
        self.assertIn('Keep focus on the selected dropdown option.', attached)
        self.assertNotIn('diff --git', attached)
        self.assertNotIn('base\n', attached)
        self.assertNotIn('keyboard\n', attached)
        args = json.loads((self.root / 'invoked').read_text())
        self.assertEqual(args[args.index('--model') + 1], 'openai/gpt-6-luna-fast#none')
        self.assertIn('Summarize only the attached commit messages', args[-1])
        self.assertIn('shortest possible single sentence', args[-1])
        self.assertIn('Prefer reusing an existing commit subject', args[-1])
        self.assertIn('Do not enumerate commits, implementation details', args[-1])

    def test_multiple_commits_can_reuse_existing_subject(self):
        self.add_commit('...G...... [ZBX-123] adjusted dropdown focus handling', 'focus\n')
        result = self.run_changelog(SUMMARY=self.subject)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.entry.read_text(), self.subject + ' (ggrigorjevs)\n')

    def test_upstream_commits_for_other_tickets_are_not_summary_input(self):
        self.git('commit', '--amend', '-qm',
                 '.......... [DEV-4774] unrelated upstream test changes')
        self.add_commit(self.subject, 'selection\nfixed\n')
        self.add_commit('..F....... [ZBX-999] unrelated upstream fix\n\n'
                        '...G...... [ZBX-123] mentioned only in another ticket body',
                        'other fix\n')
        self.add_commit('...G...... [ZBX-123] fixed keyboard navigation', 'keyboard\n')
        result = self.run_changelog()
        self.assertEqual(result.returncode, 0, result.stderr)
        attached = (self.root / 'input').read_text()
        self.assertIn(self.subject, attached)
        self.assertIn('fixed keyboard navigation', attached)
        self.assertNotIn('DEV-4774', attached)
        self.assertNotIn('ZBX-999', attached)
        self.assertNotIn('mentioned only', attached)

    def test_single_ticket_commit_does_not_need_ai_despite_upstream_commits(self):
        self.add_commit('..F....... [ZBX-999] unrelated upstream fix', 'other fix\n')
        result = self.run_changelog()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.entry.read_text(), self.subject + ' (ggrigorjevs)\n')
        self.assertFalse((self.root / 'invoked').exists())

    def test_rerun_reuses_committed_entry_without_extra_commit(self):
        self.assertEqual(self.run_changelog().returncode, 0)
        head = self.git('rev-parse', 'HEAD')
        result = self.run_changelog()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.git('rev-parse', 'HEAD'), head)
        self.assertIn('Using committed', result.stdout)

    def test_unrelated_staged_and_unstaged_changes_are_preserved(self):
        (self.repo / 'other').write_text('staged\n')
        self.git('add', 'other')
        (self.repo / 'code').write_text('uncommitted\n')
        result = self.run_changelog()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.git('diff', '--cached', '--name-only'), 'other')
        self.assertEqual(self.git('diff', '--name-only'), 'code')
        self.assertEqual(self.git('show', 'HEAD:code'), 'selection')

    def test_uncommitted_entry_is_not_overwritten(self):
        self.entry.parent.mkdir(parents=True)
        self.entry.write_text('my draft\n')
        head = self.git('rev-parse', 'HEAD')
        result = self.run_changelog()
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(self.entry.read_text(), 'my draft\n')
        self.assertEqual(self.git('rev-parse', 'HEAD'), head)

    def test_invalid_or_failed_generation_never_creates_entry(self):
        self.add_commit('...G...... [ZBX-123] fixed keyboard navigation', 'keyboard\n')
        head = self.git('rev-parse', 'HEAD')
        for extra in [
            {'FAIL': '1'},
            {'SUMMARY': 'not a commit'},
            {'SUMMARY': '...G...... [ZBX-999] wrong ticket'},
            {'SUMMARY': '...F...... [ZBX-123] wrong prefix'},
            {'SUMMARY': '...G...... [ZBX-123] first\nsecond'},
            {'SUMMARY': ''},
        ]:
            with self.subTest(extra=extra):
                result = self.run_changelog(**extra)
                self.assertNotEqual(result.returncode, 0)
                self.assertFalse(self.entry.exists())
                self.assertEqual(self.git('rev-parse', 'HEAD'), head)

    def test_existing_invalid_entry_blocks_workflow(self):
        self.entry.parent.mkdir(parents=True)
        self.entry.write_text(self.subject + ' (ggrigorjevs)\n\n')
        self.git('add', '.')
        self.git('commit', '-qm', 'Existing changelog')
        result = self.run_changelog()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('exactly one line', result.stderr)

    def test_modified_committed_entry_blocks_workflow(self):
        self.assertEqual(self.run_changelog().returncode, 0)
        self.entry.write_text('my edits\n')
        result = self.run_changelog()
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(self.entry.read_text(), 'my edits\n')

    def setup_origin(self):
        remote = self.root / 'remote.git'
        self.git('init', '--bare', '-q', str(remote))
        self.git('remote', 'add', 'origin', str(remote))
        self.git('push', '-q', 'origin', 'base:master')
        zbx_conf = self.root / 'zbx_conf'
        zbx_conf.write_text("release_versions=''\ndevelopment_versions='7.0 7.4'\n")
        self.env['ZBX_CONF'] = str(zbx_conf)

    def test_standalone_all_fetches_base_and_commits_without_pushing(self):
        self.setup_origin()
        other = self.root / 'other'
        unrelated = self.root / 'unrelated'
        self.git('worktree', 'add', '-q', '-b', 'feature/ZBX-123-7.4', str(other))
        self.git('worktree', 'add', '-q', '-b', 'ZBX-999-7.4', str(unrelated))
        original = self.git('rev-parse', 'HEAD')
        result = subprocess.run(['bash', str(ZB_SCRIPT), 'changelog', '--all'],
                                cwd=self.repo, env=self.env, capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.entry.read_text(), self.subject + ' (ggrigorjevs)\n')
        self.assertEqual((other / 'ChangeLog.d/bugfix/ZBX-123').read_text(),
                         self.entry.read_text())
        self.assertEqual(self.git('rev-parse', 'ZBX-999-7.4'), original)
        self.assertEqual(self.git('ls-remote', 'origin', 'refs/heads/feature/*'), '')
        self.assertFalse((self.root / 'pr-payload.json').exists())

    def test_standalone_dry_run_needs_no_remote_and_does_not_generate(self):
        original = self.git('rev-parse', 'HEAD')
        result = subprocess.run(['bash', str(ZB_SCRIPT), 'changelog', '--dry-run'],
                                cwd=self.repo, env=self.env, capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn('Would validate/reuse or generate and commit', result.stdout)
        self.assertEqual(self.git('rev-parse', 'HEAD'), original)
        self.assertFalse(self.entry.exists())
        self.assertFalse((self.root / 'invoked').exists())

    def test_standalone_feature_is_skipped_without_remote_or_config(self):
        self.git('branch', '-m', 'feature/ZBXNEXT-123-7.0')
        original = self.git('rev-parse', 'HEAD')
        result = subprocess.run(['bash', str(ZB_SCRIPT), 'changelog'],
                                cwd=self.repo, env=self.env, capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn('no bugfix changelog required', result.stdout)
        self.assertEqual(self.git('rev-parse', 'HEAD'), original)
        self.assertFalse(self.entry.exists())

    def test_standalone_missing_base_fails_without_committing(self):
        original = self.git('rev-parse', 'HEAD')
        result = subprocess.run(['bash', str(ZB_SCRIPT), 'changelog', '--base', 'missing'],
                                cwd=self.repo, env=self.env, capture_output=True, text=True)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("base ref 'missing' is unavailable", result.stderr)
        self.assertEqual(self.git('rev-parse', 'HEAD'), original)
        self.assertFalse(self.entry.exists())

    def run_pr(self, flags=()):
        self.setup_origin()
        for command in ['open', 'jenkins-test']:
            (self.bin / command).write_text('#!/bin/sh\nexit 0\n')
            (self.bin / command).chmod(0o755)
        # Keep the real main flow, Git operations and changelog functions.
        # Replace external services only, so no real PR or Jira issue is touched.
        overrides = r'''
load_tokens() { :; }
validate_reviewer() {
  reviewer_name=HunterCRS
  reviewer_slug=HunterCRS
  reviewer_display=HunterCRS
}
load_open_pull_requests() { printf '[]' > "$tmp_dir/open-prs.json"; }
fetch_jira_comments() { printf '[]' > "$tmp_dir/jira-comments.json"; }
update_pr_jira_comment() { :; }
add_translation_comment_if_needed() { :; }
resolve_jira_ticket() { :; }
assign_jira_ticket() { :; }
api_request() {
  case "$2 $3" in
    'POST https://bitbucket.invalid/rest/api/1.0/projects/ZBX/repos/zabbix/pull-requests')
      cp "$4" "$TEST_DIR/pr-payload.json"
      printf '{"id": 42}' > "$5"
      printf '201'
      ;;
    *) return 1 ;;
  esac
}
'''
        main = SCRIPT.read_text().split("\nmode='current'", 1)[1]
        script = self.root / 'test-pr'
        script.write_text(FUNCTIONS + overrides + "\nmode='current'" + main)
        return subprocess.run(['bash', str(script), *flags], cwd=self.repo,
                              env=dict(self.env, ZBX_JIRA_URL='https://jira.invalid',
                                       ZBX_BITBUCKET_URL='https://bitbucket.invalid'),
                              capture_output=True, text=True)

    def test_pr_push_includes_changelog_and_title_excludes_changelog_commit(self):
        self.assertEqual(self.run_changelog().returncode, 0)
        result = self.run_pr()
        self.assertEqual(result.returncode, 0, result.stderr)
        payload = json.loads((self.root / 'pr-payload.json').read_text())
        self.assertEqual(payload['title'], '[ZBX-123] fixed dropdown selection')
        self.assertEqual(self.git('show', 'origin/feature/ZBX-123-7.0:ChangeLog.d/bugfix/ZBX-123'),
                         self.subject + ' (ggrigorjevs)')

    def test_pr_creates_and_pushes_missing_changelog(self):
        result = self.run_pr()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.git('show', 'origin/feature/ZBX-123-7.0:ChangeLog.d/bugfix/ZBX-123'),
                         self.subject + ' (ggrigorjevs)')

    def test_zbxnext_pr_does_not_create_bugfix_changelog(self):
        self.git('branch', '-m', 'ZBXNEXT-123-7.0')
        self.git('commit', '--amend', '-qm',
                 '...G...... [ZBXNEXT-123] added dropdown navigation')
        head = self.git('rev-parse', 'HEAD')
        result = self.run_pr()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertFalse((self.repo / 'ChangeLog.d').exists())
        self.assertEqual(self.git('rev-parse', 'HEAD'), head)
        payload = json.loads((self.root / 'pr-payload.json').read_text())
        self.assertEqual(payload['title'], '[ZBXNEXT-123] added dropdown navigation')
        self.assertEqual(self.git('rev-parse', 'origin/feature/ZBXNEXT-123-7.0'), head)

    def test_feature_prefixed_zbxnext_all_selects_only_matching_ticket(self):
        self.git('branch', '-m', 'feature/ZBXNEXT-123-7.0')
        self.git('worktree', 'add', '-q', '-b', 'feature/ZBXNEXT-123-7.4',
                 str(self.root / 'other'))
        self.git('worktree', 'add', '-q', '-b', 'ZBX-123-7.4',
                 str(self.root / 'bug'))
        result = self.run_pr(flags=('--all',))
        self.assertEqual(result.returncode, 0, result.stderr)
        for version in ['7.0', '7.4']:
            self.git('rev-parse', f'origin/feature/ZBXNEXT-123-{version}')
        self.assertEqual(self.git('ls-remote', 'origin', 'refs/heads/feature/ZBX-*'), '')
        self.assertFalse((self.repo / 'ChangeLog.d').exists())

    def test_all_commits_changelog_in_each_version_worktree(self):
        other = self.root / 'other'
        self.git('worktree', 'add', '-q', '-b', 'ZBX-123-7.4', str(other))
        result = self.run_pr(flags=('--all',))
        self.assertEqual(result.returncode, 0, result.stderr)
        for version in ['7.0', '7.4']:
            self.assertEqual(
                self.git('show', f'origin/feature/ZBX-123-{version}:ChangeLog.d/bugfix/ZBX-123'),
                self.subject + ' (ggrigorjevs)')

    def test_generation_failure_blocks_push_and_pr_creation(self):
        self.add_commit('...G...... [ZBX-123] fixed keyboard navigation', 'keyboard\n')
        self.env['FAIL'] = '1'
        result = self.run_pr()
        self.assertNotEqual(result.returncode, 0)
        self.assertFalse((self.root / 'pr-payload.json').exists())
        self.assertEqual(self.git('ls-remote', 'origin', 'refs/heads/feature/*'), '')

    def test_dry_run_does_not_generate_commit_or_push(self):
        self.add_commit('...G...... [ZBX-123] fixed keyboard navigation', 'keyboard\n')
        head = self.git('rev-parse', 'HEAD')
        result = self.run_pr(flags=('--dry-run',))
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertFalse(self.entry.exists())
        self.assertFalse((self.root / 'invoked').exists())
        self.assertFalse((self.root / 'pr-payload.json').exists())
        self.assertEqual(self.git('rev-parse', 'HEAD'), head)
        self.assertEqual(self.git('ls-remote', 'origin', 'refs/heads/feature/*'), '')


class WorktreeSelectionTests(unittest.TestCase):
    def test_default_and_current_select_only_current_worktree(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            zbx_conf = root / 'zbx_conf'
            zbx_conf.write_text(
                "release_versions='7.0 7.4'\ndevelopment_versions='8.0'\n")
            repo = root / 'repo'
            other = root / 'other'
            subprocess.run(['git', 'init', '-q', '-b', 'ZBX-123-7.0', str(repo)], check=True)
            subprocess.run(['git', '-C', str(repo), '-c', 'user.name=Test',
                            '-c', 'user.email=test@example.com', 'commit', '-q',
                            '--allow-empty', '-m', 'Initial'], check=True)
            subprocess.run(['git', '-C', str(repo), 'worktree', 'add', '-q',
                            '-b', 'ZBX-123-7.4', str(other)], check=True)
            for flags in [[], ['--current'], ['--all']]:
                with self.subTest(flags=flags):
                    result = subprocess.run(['bash', str(SCRIPT), '--jenkins', '--dry-run', *flags],
                                            cwd=repo, capture_output=True, text=True,
                                            env=dict(os.environ, ZBX_CONF=str(zbx_conf)))
                    self.assertEqual(result.returncode, 0, result.stderr)
                    self.assertIn('  ZBX-123-7.0\n', result.stdout)
                    self.assertEqual('  ZBX-123-7.4\n' in result.stdout, flags == ['--all'])


if __name__ == '__main__':
    unittest.main()
