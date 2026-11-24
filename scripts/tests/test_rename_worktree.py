from pathlib import Path
import subprocess
import tempfile
import unittest


ZSHRC = Path(__file__).resolve().parents[2] / 'zsh/.zshrc'
FUNCTION = ZSHRC.read_text().split('function rename-worktree() {', 1)[1].split('\n# PATH', 1)[0]
FUNCTION = 'function rename-worktree() {' + FUNCTION


class RenameWorktreeTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name).resolve()
        self.repo = self.root / 'main'
        self.worktree = self.root / 'feature'
        self.git('init', str(self.repo))
        self.git('-C', str(self.repo), '-c', 'user.name=Test',
                 '-c', 'user.email=test@example.com', 'commit', '--allow-empty', '-m', 'Initial')
        self.git('-C', str(self.repo), 'worktree', 'add', '-b', 'feature', str(self.worktree))
        (self.worktree / 'nested dir').mkdir()
        (self.worktree / 'nested dir/file').write_text('uncommitted')

    def git(self, *args):
        return subprocess.check_output(['git', *args], text=True, stderr=subprocess.DEVNULL)

    def rename(self, *args, cwd=None):
        return subprocess.run(
            ['zsh', '-f', '-c', FUNCTION + '\nrename-worktree "$@" || exit $?\npwd -P',
             'test', *args],
            cwd=cwd or self.worktree / 'nested dir', capture_output=True, text=True)

    def assert_renamed(self, name, *args):
        result = self.rename(*args)
        target = self.root / name
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout.strip(), str(target / 'nested dir'))
        self.assertFalse(self.worktree.exists())
        self.assertEqual((target / 'nested dir/file').read_text(), 'uncommitted')
        expected_branch = name if '--branch' in args else 'feature'
        self.assertEqual(self.git('-C', str(target), 'branch', '--show-current').strip(), expected_branch)
        self.assertIn(str(target), self.git('-C', str(self.repo), 'worktree', 'list', '--porcelain'))

    def test_rename(self):
        self.assert_renamed('new name', 'new name')

    def test_prefix(self):
        self.assert_renamed('review-feature', '--prefix', 'review-')

    def test_suffix(self):
        self.assert_renamed('feature-done', '--suffix', '-done')

    def test_combined_affixes(self):
        self.assert_renamed('review-feature-done', '--prefix', 'review-', '--affix', '-done')

    def test_rename_branch(self):
        self.assert_renamed('renamed', 'renamed', '--branch')

    def test_rename_branch_with_affixes(self):
        self.assert_renamed('review-feature-done', '--branch', '--prefix', 'review-', '--suffix', '-done')

    def test_branch_only_when_directory_name_matches(self):
        self.git('-C', str(self.worktree), 'branch', '-m', 'different')
        result = self.rename('--branch')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.git('-C', str(self.worktree), 'branch', '--show-current').strip(), 'feature')

    def test_branch_preflight_failure_leaves_worktree_unchanged(self):
        self.git('-C', str(self.repo), 'branch', 'taken')
        for name in ['taken', 'invalid name']:
            with self.subTest(name=name):
                result = self.rename('--branch', name)
                self.assertNotEqual(result.returncode, 0)
                self.assertTrue(self.worktree.exists())
                self.assertFalse((self.root / name).exists())
                self.assertEqual(self.git('-C', str(self.worktree), 'branch', '--show-current').strip(), 'feature')

    def test_detached_head_rejected_before_move(self):
        self.git('-C', str(self.worktree), 'switch', '--detach')
        result = self.rename('--branch', 'renamed')
        self.assertNotEqual(result.returncode, 0)
        self.assertTrue(self.worktree.exists())
        self.assertFalse((self.root / 'renamed').exists())

    def test_failed_move_does_not_rename_branch(self):
        self.git('-C', str(self.repo), 'worktree', 'lock', str(self.worktree))
        result = self.rename('--branch', 'renamed')
        self.assertNotEqual(result.returncode, 0)
        self.assertTrue(self.worktree.exists())
        self.assertEqual(self.git('-C', str(self.worktree), 'branch', '--show-current').strip(), 'feature')

    def test_existing_destination_is_untouched(self):
        (self.root / 'taken').mkdir()
        result = self.rename('taken')
        self.assertNotEqual(result.returncode, 0)
        self.assertTrue(self.worktree.exists())
        self.assertTrue((self.root / 'taken').is_dir())

    def test_rejects_invalid_arguments(self):
        for args in [(), ('../outside',), ('.',), ('..',), ('--prefix',), ('--unknown',)]:
            with self.subTest(args=args):
                self.assertNotEqual(self.rename(*args).returncode, 0)
                self.assertTrue(self.worktree.exists())

    def test_rejects_main_worktree(self):
        result = self.rename('renamed', cwd=self.repo)
        self.assertNotEqual(result.returncode, 0)
        self.assertTrue(self.repo.exists())

    def test_noop(self):
        result = self.rename('feature')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertTrue(self.worktree.exists())


if __name__ == '__main__':
    unittest.main()
