#!/usr/bin/env python3
"""Evaluate and queue Dependabot patch/minor PRs for GitHub auto-merge."""

from __future__ import annotations

import json
import os
import re
import subprocess
import sys

ALLOWED_UPDATE_TYPES = frozenset({
    "version-update:semver-patch",
    "version-update:semver-minor",
})
BLOCKED_ECOSYSTEMS = frozenset({"github-actions", "docker"})
DEPENDABOT_LOGIN = "dependabot[bot]"
MAX_PR_PAGES = 50


def extract_ecosystem(head_ref: str) -> str | None:
    """Extract and normalize the package ecosystem from a Dependabot branch name."""
    if not isinstance(head_ref, str) or not head_ref.startswith("dependabot/"):
        return None
    parts = head_ref.split("/")
    if len(parts) < 3 or not parts[1]:
        return None
    ecosystem = parts[1].strip()
    if ecosystem == "github_actions":
        return "github-actions"
    return ecosystem


def parse_update_types(commit_message: str) -> list[str]:
    """Parse update-type entries from Dependabot's YAML commit trailer."""
    if not isinstance(commit_message, str) or not commit_message:
        return []

    lines = commit_message.splitlines()
    # Dependabot appends a YAML document bounded by `---` and `...` at the end.
    start_idx = None
    for idx in range(len(lines) - 1, -1, -1):
        if lines[idx].strip() == "---":
            start_idx = idx + 1
            break
    if start_idx is None:
        return []

    in_updated_deps = False
    update_types: list[str] = []
    for raw_line in lines[start_idx:]:
        stripped = raw_line.strip()
        if stripped == "...":
            break
        if not stripped or stripped.startswith("#"):
            continue
        if stripped == "updated-dependencies:":
            in_updated_deps = True
            continue
        if not in_updated_deps:
            continue
        # Exit block if another top-level YAML key starts without indentation.
        if not raw_line[0].isspace() and not stripped.startswith("-"):
            break
        match = re.match(r"^(?:-\s*)?update-type:\s*(.+?)\s*$", stripped)
        if match:
            value = match.group(1).strip().strip("'\"")
            if value:
                update_types.append(value)

    return update_types


def evaluate_pr(pr: dict, commits: list[dict], repo_full_name: str) -> tuple[bool, str]:
    """Return (should_auto_merge, reason) using fail-closed policy checks."""
    if pr.get("state") != "open":
        return False, f"PR state is '{pr.get('state')}', not 'open'"
    if pr.get("draft", False):
        return False, "PR is a draft"

    user_login = (pr.get("user") or {}).get("login")
    if user_login != DEPENDABOT_LOGIN:
        return False, f"PR author '{user_login}' is not '{DEPENDABOT_LOGIN}'"

    head_repo = ((pr.get("head") or {}).get("repo") or {}).get("full_name")
    if not head_repo or head_repo != repo_full_name:
        return False, f"PR head repo '{head_repo}' does not match '{repo_full_name}'"

    base_ref = (pr.get("base") or {}).get("ref")
    if base_ref != "master":
        return False, f"PR base branch '{base_ref}' is not 'master'"

    if pr.get("auto_merge"):
        return False, "already queued for auto-merge"

    head_ref = (pr.get("head") or {}).get("ref") or ""
    ecosystem = extract_ecosystem(head_ref)
    if ecosystem is None:
        return False, f"head branch '{head_ref}' is not a Dependabot branch"
    if ecosystem in BLOCKED_ECOSYSTEMS:
        return False, f"ecosystem='{ecosystem}' requires manual review"

    if not commits:
        return False, "PR has no commits"

    for commit in commits:
        author_login = (commit.get("author") or {}).get("login")
        if author_login != DEPENDABOT_LOGIN:
            return (
                False,
                f"commit {str(commit.get('sha', ''))[:12]} author '{author_login}' is not '{DEPENDABOT_LOGIN}'",
            )

    latest_message = ((commits[-1].get("commit") or {}).get("message")) or ""
    update_types = parse_update_types(latest_message)
    if not update_types:
        return False, f"ecosystem='{ecosystem}', no update-type metadata found in latest commit"

    disallowed = sorted({t for t in update_types if t not in ALLOWED_UPDATE_TYPES})
    if disallowed:
        return False, f"ecosystem='{ecosystem}', disallowed update-types={disallowed}"

    return True, f"ecosystem='{ecosystem}', update-types={sorted(set(update_types))}"


def _run_gh(args: list[str]) -> str:
    proc = subprocess.run(["gh", *args], capture_output=True, text=True)
    if proc.returncode != 0:
        raise RuntimeError(f"gh {' '.join(args)} failed ({proc.returncode}): {proc.stderr.strip()}")
    return proc.stdout


def _gh_api_json(endpoint: str) -> object:
    return json.loads(_run_gh(["api", endpoint]))


def _parse_pr_numbers(raw: str) -> list[int]:
    text = (raw or "").strip()
    if not text:
        return []
    if text.startswith("["):
        parsed = json.loads(text)
        return [int(item) for item in parsed if str(item).isdigit()]
    return [int(part.strip()) for part in text.split(",") if part.strip().isdigit()]


def _resolve_candidate_prs(
    repo: str,
    event_name: str,
    pr_numbers_raw: str,
    head_sha: str,
    dispatch_pr_number: str,
) -> list[int]:
    if event_name == "workflow_dispatch":
        cleaned = (dispatch_pr_number or "").strip()
        if cleaned:
            if not re.fullmatch(r"[0-9]+", cleaned):
                raise ValueError(f"Invalid pr_number input: {cleaned!r}")
            return [int(cleaned)]
        pulls = _gh_api_json(f"repos/{repo}/pulls?state=open&per_page={MAX_PR_PAGES}")
        return [
            int(pr["number"])
            for pr in pulls  # type: ignore[union-attr]
            if (pr.get("user") or {}).get("login") == DEPENDABOT_LOGIN
        ]

    pr_numbers = _parse_pr_numbers(pr_numbers_raw)
    if pr_numbers:
        return pr_numbers

    if head_sha:
        pulls = _gh_api_json(f"repos/{repo}/pulls?state=open&per_page={MAX_PR_PAGES}")
        return [
            int(pr["number"])
            for pr in pulls  # type: ignore[union-attr]
            if (pr.get("head") or {}).get("sha") == head_sha
        ]
    return []


def _write_summary(lines: list[str]) -> None:
    summary_path = os.environ.get("GITHUB_STEP_SUMMARY", "").strip()
    if not summary_path:
        return
    with open(summary_path, "a", encoding="utf-8") as handle:
        handle.write("\n".join(lines) + "\n")


def main() -> int:
    repo = os.environ.get("GITHUB_REPOSITORY", "").strip()
    if not repo:
        print("GITHUB_REPOSITORY is required", file=sys.stderr)
        return 1

    event_name = os.environ.get("EVENT_NAME", "").strip()
    pr_numbers_raw = os.environ.get("WORKFLOW_RUN_PR_NUMBERS", "")
    head_sha = os.environ.get("WORKFLOW_RUN_HEAD_SHA", "").strip()
    dispatch_pr_number = os.environ.get("DISPATCH_PR_NUMBER", "").strip()

    candidate_prs = _resolve_candidate_prs(
        repo=repo,
        event_name=event_name,
        pr_numbers_raw=pr_numbers_raw,
        head_sha=head_sha,
        dispatch_pr_number=dispatch_pr_number,
    )

    if not candidate_prs:
        msg = "No matching open pull requests to evaluate."
        print(msg)
        _write_summary([msg])
        return 0

    summary_lines = ["### Dependabot Auto-Merge Evaluation", ""]
    for pr_number in candidate_prs:
        pr = _gh_api_json(f"repos/{repo}/pulls/{pr_number}")
        commits = _gh_api_json(f"repos/{repo}/pulls/{pr_number}/commits?per_page=100")
        allowed, reason = evaluate_pr(pr, commits, repo)  # type: ignore[arg-type]
        if allowed:
            pr_url = pr["html_url"]  # type: ignore[index]
            _run_gh(["pr", "merge", "--auto", "--merge", pr_url])
            line = f"- PR #{pr_number}: enabled auto-merge ({reason})"
        else:
            line = f"- PR #{pr_number}: left for manual review ({reason})"
        print(line)
        summary_lines.append(line)

    _write_summary(summary_lines)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
