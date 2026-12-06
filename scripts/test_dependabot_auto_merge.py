#!/usr/bin/env python3
"""Unit tests for scripts/dependabot-auto-merge.py."""

from __future__ import annotations

import importlib.util
import pathlib
import unittest

SCRIPT_PATH = pathlib.Path(__file__).resolve().parent / "dependabot-auto-merge.py"
SPEC = importlib.util.spec_from_file_location("dependabot_auto_merge", SCRIPT_PATH)
assert SPEC is not None and SPEC.loader is not None
MODULE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(MODULE)

REPO = "siewong007/hotel-app-rust"


def make_pr(
    *,
    head_ref: str = "dependabot/cargo/hotel-app-be/backend-cargo-minor-patch-a8bed1d619",
    user_login: str = "dependabot[bot]",
    head_repo: str | None = REPO,
    base_ref: str = "master",
    state: str = "open",
    draft: bool = False,
    auto_merge: dict | None = None,
) -> dict:
    return {
        "number": 42,
        "state": state,
        "draft": draft,
        "auto_merge": auto_merge,
        "html_url": f"https://github.com/{REPO}/pull/42",
        "user": {"login": user_login},
        "base": {"ref": base_ref},
        "head": {
            "ref": head_ref,
            "sha": "deadbeef" * 5,
            "repo": None if head_repo is None else {"full_name": head_repo},
        },
    }


def make_commit(message: str, author_login: str | None = "dependabot[bot]") -> dict:
    return {
        "sha": "abc123def456",
        "author": None if author_login is None else {"login": author_login},
        "commit": {"message": message},
    }


CARGO_PATCH_MSG = """chore(deps): bump the backend-cargo-minor-patch group

---
updated-dependencies:
- dependency-name: clap
  dependency-version: 4.6.10
  dependency-type: direct:production
  update-type: version-update:semver-patch
  dependency-group: backend-cargo-minor-patch
- dependency-name: anyhow
  dependency-version: 1.0.105
  dependency-type: direct:production
  update-type: version-update:semver-patch
  dependency-group: backend-cargo-minor-patch
...

Signed-off-by: dependabot[bot] <support@github.com>
"""

GRADLE_MINOR_MSG = """chore(deps): bump gradle-wrapper

---
updated-dependencies:
- dependency-name: gradle-wrapper
  dependency-version: 9.9.3
  dependency-type: direct:production
  update-type: version-update:semver-minor
  dependency-group: android-dependencies-minor-patch
...
"""

BUN_MIXED_MSG = """chore(deps): bump frontend-bun-minor-patch

---
updated-dependencies:
- dependency-name: "@babel/core"
  dependency-version: 8.1.4
  update-type: version-update:semver-patch
- dependency-name: "@mui/material"
  dependency-version: 9.6.0
  update-type: version-update:semver-minor
...
"""

ACTIONS_PATCH_MSG = """chore(deps): bump the actions-minor-patch group

---
updated-dependencies:
- dependency-name: github/codeql-action/init
  dependency-version: 4.39.5
  update-type: version-update:semver-patch
...
"""

MIXED_MAJOR_MSG = """chore(deps): bump mixed major and patch

---
updated-dependencies:
- dependency-name: foo
  update-type: version-update:semver-patch
- dependency-name: bar
  update-type: version-update:semver-major
...
"""


class DependabotAutoMergeTest(unittest.TestCase):
    def test_allows_cargo_patch_group(self) -> None:
        allowed, reason = MODULE.evaluate_pr(make_pr(), [make_commit(CARGO_PATCH_MSG)], REPO)
        self.assertTrue(allowed, reason)
        self.assertIn("ecosystem='cargo'", reason)

    def test_allows_gradle_minor_group(self) -> None:
        pr = make_pr(head_ref="dependabot/gradle/hotel-android/android-dependencies-minor-patch-8d074ac431")
        allowed, reason = MODULE.evaluate_pr(pr, [make_commit(GRADLE_MINOR_MSG)], REPO)
        self.assertTrue(allowed, reason)
        self.assertIn("ecosystem='gradle'", reason)

    def test_allows_bun_mixed_minor_and_patch_group(self) -> None:
        pr = make_pr(head_ref="dependabot/bun/hotel-web-fe/frontend-bun-minor-patch-4a85d5e997")
        allowed, reason = MODULE.evaluate_pr(pr, [make_commit(BUN_MIXED_MSG)], REPO)
        self.assertTrue(allowed, reason)
        self.assertIn("ecosystem='bun'", reason)

    def test_blocks_github_actions_even_when_patch(self) -> None:
        pr = make_pr(head_ref="dependabot/github_actions/actions-minor-patch-dd39455b1f")
        allowed, reason = MODULE.evaluate_pr(pr, [make_commit(ACTIONS_PATCH_MSG)], REPO)
        self.assertFalse(allowed)
        self.assertIn("github-actions", reason)

    def test_blocks_docker_even_when_patch(self) -> None:
        pr = make_pr(head_ref="dependabot/docker/hotel-app-be/backend-images-minor-patch-123456")
        allowed, reason = MODULE.evaluate_pr(pr, [make_commit(CARGO_PATCH_MSG)], REPO)
        self.assertFalse(allowed)
        self.assertIn("docker", reason)

    def test_blocks_major_update_even_alongside_patch(self) -> None:
        allowed, reason = MODULE.evaluate_pr(make_pr(), [make_commit(MIXED_MAJOR_MSG)], REPO)
        self.assertFalse(allowed)
        self.assertIn("version-update:semver-major", reason)

    def test_blocks_missing_trailer_or_unknown_update_type(self) -> None:
        allowed, _ = MODULE.evaluate_pr(make_pr(), [make_commit("chore: no trailer")], REPO)
        self.assertFalse(allowed)

        unknown_msg = "---\nupdated-dependencies:\n- update-type: custom\n...\n"
        allowed2, _ = MODULE.evaluate_pr(make_pr(), [make_commit(unknown_msg)], REPO)
        self.assertFalse(allowed2)

    def test_blocks_untrusted_pr_or_commits(self) -> None:
        self.assertFalse(MODULE.evaluate_pr(make_pr(user_login="evil"), [make_commit(CARGO_PATCH_MSG)], REPO)[0])
        self.assertFalse(MODULE.evaluate_pr(make_pr(head_repo="evil/hotel-app-rust"), [make_commit(CARGO_PATCH_MSG)], REPO)[0])
        self.assertFalse(MODULE.evaluate_pr(make_pr(head_repo=None), [make_commit(CARGO_PATCH_MSG)], REPO)[0])
        self.assertFalse(MODULE.evaluate_pr(make_pr(draft=True), [make_commit(CARGO_PATCH_MSG)], REPO)[0])
        self.assertFalse(MODULE.evaluate_pr(make_pr(base_ref="develop"), [make_commit(CARGO_PATCH_MSG)], REPO)[0])
        self.assertFalse(MODULE.evaluate_pr(make_pr(head_ref="feature/not-dependabot"), [make_commit(CARGO_PATCH_MSG)], REPO)[0])
        self.assertFalse(
            MODULE.evaluate_pr(
                make_pr(),
                [make_commit(CARGO_PATCH_MSG, "dependabot[bot]"), make_commit(CARGO_PATCH_MSG, "human-actor")],
                REPO,
            )[0]
        )

    def test_skips_when_auto_merge_already_enabled(self) -> None:
        pr = make_pr(auto_merge={"enabled_by": {"login": "siewong007"}})
        allowed, reason = MODULE.evaluate_pr(pr, [make_commit(CARGO_PATCH_MSG)], REPO)
        self.assertFalse(allowed)
        self.assertIn("already queued", reason)


if __name__ == "__main__":
    unittest.main()
