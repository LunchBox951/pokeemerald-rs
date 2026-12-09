#!/usr/bin/env python3
"""Regression tests for the direct channel ladder and its workflow contract."""

import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import unittest

import channel_ladder


REPOSITORY_ROOT = Path(__file__).resolve().parent.parent
PROMOTE_WORKFLOW = (REPOSITORY_ROOT / ".github/workflows/promote.yml").read_text()
CI_WORKFLOW = (REPOSITORY_ROOT / ".github/workflows/ci.yml").read_text()
RELEASE_WORKFLOW = (REPOSITORY_ROOT / ".github/workflows/release.yml").read_text()
RELEASE_WORKFLOW_FLAT = RELEASE_WORKFLOW.replace("\\\n", " ")
SOURCE_GATE_WORKFLOW = (
    REPOSITORY_ROOT / ".github/workflows/channel-merge-policy.yml"
).read_text()
READINESS_RECORDER = (
    REPOSITORY_ROOT / "scripts/record_nightly_readiness.py"
).read_text()


MERGE_ATTEMPT_SCHEDULE = "17 2,5,8,11,14,17,20,23 * * *"


def _extract_bash_function(source: str, name: str) -> str:
    """Pull one top-level ``name() { ... }`` bash function out of workflow text."""

    match = re.search(rf"( *){re.escape(name)}\(\) \{{.*?\n\1\}}", source, re.DOTALL)
    if not match:
        raise AssertionError(f"could not locate bash function {name!r} in workflow text")
    return match.group(0)


def _extract_line(source: str, prefix: str) -> str:
    """Pull the single line whose stripped text starts with ``prefix``."""

    for line in source.splitlines():
        if line.strip().startswith(prefix):
            return line.strip()
    raise AssertionError(f"could not find a line starting with {prefix!r}")


class ChannelLadderTest(unittest.TestCase):
    def test_exact_source_for_every_protected_channel(self):
        self.assertEqual(channel_ladder.source_for("unstable"), "dev")
        self.assertEqual(channel_ladder.source_for("stable"), "unstable")
        self.assertEqual(channel_ladder.source_for("main"), "stable")

    def test_unknown_target_fails_closed(self):
        with self.assertRaisesRegex(ValueError, "unknown channel target"):
            channel_ladder.source_for("release/0.1")

    def test_exact_target_for_every_promotion_source(self):
        self.assertEqual(channel_ladder.target_for("dev"), "unstable")
        self.assertEqual(channel_ladder.target_for("unstable"), "stable")
        self.assertEqual(channel_ladder.target_for("stable"), "main")

    def test_unknown_source_fails_closed(self):
        with self.assertRaisesRegex(ValueError, "unknown channel source"):
            channel_ladder.target_for("feature/example")

    def test_staggered_toronto_schedule(self):
        self.assertEqual(
            channel_ladder.operation_for_schedule("17 0 * * *"),
            "open-unstable",
        )
        self.assertEqual(
            channel_ladder.operation_for_schedule("47 0 * * *"),
            "open-stable",
        )
        self.assertEqual(
            channel_ladder.operation_for_schedule("17 1 * * *"),
            "open-main",
        )
        self.assertEqual(
            channel_ladder.operation_for_schedule(MERGE_ATTEMPT_SCHEDULE),
            "merge-unstable",
        )

    def test_merge_attempts_repeat_every_three_hours_through_the_day(self):
        hours = MERGE_ATTEMPT_SCHEDULE.split()[1].split(",")
        self.assertEqual(hours, [str(hour) for hour in range(2, 24, 3)])

    def test_retired_single_merge_attempt_fails_closed(self):
        with self.assertRaisesRegex(ValueError, "unknown promotion schedule"):
            channel_ladder.operation_for_schedule("17 2 * * *")

    def test_unknown_schedule_fails_closed(self):
        with self.assertRaisesRegex(ValueError, "unknown promotion schedule"):
            channel_ladder.operation_for_schedule("0 0 * * *")

    def test_only_unstable_has_an_automated_merge_operation(self):
        merge_operations = {
            operation
            for operation in channel_ladder.SCHEDULED_OPERATION.values()
            if operation.startswith("merge-")
        }
        self.assertEqual(merge_operations, {"merge-unstable"})


class VersionValidationModeTest(unittest.TestCase):
    REPOSITORY = "LunchBox951/pokeemerald-rs"

    def mode(self, event, **kwargs):
        return channel_ladder.version_validation_mode(event, **kwargs)

    def test_ordinary_pull_requests_are_strict_transitions(self):
        cases = (
            {"base": "dev", "head": "feature/ci-fix"},
            {"base": "stable", "head": "feature/ci-fix"},
            {"base": "stable", "head": "dev"},
            {"base": "unstable", "head": "stable"},
        )
        for refs in cases:
            with self.subTest(**refs):
                self.assertEqual(
                    self.mode(
                        "pull_request",
                        **refs,
                        head_repository=self.REPOSITORY,
                        repository=self.REPOSITORY,
                    ),
                    channel_ladder.TRANSITION_MODE,
                )

    def test_exact_same_repository_promotions_are_cumulative(self):
        for head, base in channel_ladder.TARGET_FOR_SOURCE.items():
            with self.subTest(head=head, base=base):
                self.assertEqual(
                    self.mode(
                        "pull_request",
                        base=base,
                        head=head,
                        head_repository=self.REPOSITORY,
                        repository=self.REPOSITORY,
                    ),
                    channel_ladder.CUMULATIVE_MODE,
                )

    def test_fork_promotion_names_fall_back_to_strict(self):
        for head, base in channel_ladder.TARGET_FOR_SOURCE.items():
            with self.subTest(head=head, base=base):
                self.assertEqual(
                    self.mode(
                        "pull_request",
                        base=base,
                        head=head,
                        head_repository="someone/fork",
                        repository=self.REPOSITORY,
                    ),
                    channel_ladder.TRANSITION_MODE,
                )

    def test_channel_pushes_and_dispatch_are_cumulative(self):
        for ref in (*channel_ladder.TARGET_FOR_SOURCE, "main"):
            with self.subTest(event="push", ref=ref):
                self.assertEqual(
                    self.mode("push", ref=ref),
                    channel_ladder.CUMULATIVE_MODE,
                )
        self.assertEqual(
            self.mode("workflow_dispatch", ref="dev"),
            channel_ladder.CUMULATIVE_MODE,
        )

    def test_unknown_events_and_push_refs_fail_closed(self):
        with self.assertRaisesRegex(ValueError, "unknown channel push ref"):
            self.mode("push", ref="feature/example")
        with self.assertRaisesRegex(ValueError, "unsupported validation event"):
            self.mode("schedule", ref="dev")


class PromotionWorkflowContractTest(unittest.TestCase):
    def test_schedule_is_timezone_aware_and_runs_every_scheduled_operation(self):
        entries = re.findall(
            r'^    - cron: "([^"]+)"\n      timezone: (\S+)$',
            PROMOTE_WORKFLOW,
            flags=re.MULTILINE,
        )
        # Every cron line pairs with a timezone, and the cron list equals the
        # ladder mapping exactly: no unmapped cron and no unscheduled mapping.
        self.assertEqual(PROMOTE_WORKFLOW.count("    - cron:"), len(entries))
        self.assertEqual(
            sorted(cron for cron, _ in entries),
            sorted(channel_ladder.SCHEDULED_OPERATION),
        )
        self.assertEqual({zone for _, zone in entries}, {"America/Toronto"})

    def test_dedicated_app_has_only_required_explicit_permissions(self):
        for permission in (
            "permission-checks: read",
            "permission-contents: write",
            "permission-pull-requests: write",
            "permission-statuses: read",
        ):
            self.assertIn(permission, PROMOTE_WORKFLOW)
        self.assertNotIn("permission-administration:", PROMOTE_WORKFLOW)
        self.assertNotIn("permission-workflows:", PROMOTE_WORKFLOW)
        self.assertIn("persist-credentials: false", PROMOTE_WORKFLOW)

    def test_only_unstable_calls_the_merge_function(self):
        self.assertIn("merge-unstable) merge_unstable ;;", PROMOTE_WORKFLOW)
        self.assertNotIn("merge_stable", PROMOTE_WORKFLOW)
        self.assertNotIn("merge_main", PROMOTE_WORKFLOW)
        self.assertNotIn("--auto", PROMOTE_WORKFLOW)
        self.assertNotIn("--admin", PROMOTE_WORKFLOW)

    def test_promotion_pr_lookups_exclude_same_named_fork_branches(self):
        self.assertEqual(PROMOTE_WORKFLOW.count(".headRepository.nameWithOwner"), 3)

    def test_existing_promotion_must_have_been_opened_by_the_app(self):
        self.assertIn("--json author,headRepository,number", PROMOTE_WORKFLOW)
        self.assertIn(
            'if ! is_promotion_app_author "${existing_author}"; then', PROMOTE_WORKFLOW
        )
        self.assertIn("refusing to adopt it", PROMOTE_WORKFLOW)

    def test_nightly_merge_and_preceding_provenance_use_the_app_identity_rule(self):
        self.assertIn(
            'if ! is_promotion_app_author "$(jq -r \'.author.login\' <<<"${pr_json}")"; then',
            PROMOTE_WORKFLOW,
        )
        self.assertIn(
            'if [[ -n "${candidate_login}" ]] && is_promotion_app_author "${candidate_login}"; then',
            PROMOTE_WORKFLOW,
        )
        self.assertEqual(PROMOTE_WORKFLOW.count("is_promotion_app_author"), 4)

    def test_merge_is_immediate_and_bound_to_the_evaluated_sha(self):
        self.assertIn('"repos/${REPOSITORY}/pulls/${pr_number}/merge"', PROMOTE_WORKFLOW)
        self.assertIn('-f sha="${head_sha}"', PROMOTE_WORKFLOW)
        self.assertIn("-f merge_method=merge", PROMOTE_WORKFLOW)

    def test_player_channels_are_marked_for_manual_owner_review(self):
        self.assertIn('"${target}" == "stable"', PROMOTE_WORKFLOW)
        self.assertIn('"${target}" == "main"', PROMOTE_WORKFLOW)
        self.assertIn("labels+=(--label needs-review --label needs-operator)", PROMOTE_WORKFLOW)
        self.assertIn("never auto-merges", PROMOTE_WORKFLOW)

    def test_nightly_uses_ci_without_owner_recorded_readiness(self):
        self.assertNotIn("status_creator", PROMOTE_WORKFLOW)
        self.assertNotIn("release-readiness", PROMOTE_WORKFLOW)


class PromoteAppIdentityRuleTest(unittest.TestCase):
    """The promotion App is one identity behind two API representations:
    REST reports it as "<slug>[bot]"; GraphQL reports it as "app/<slug>".
    ``is_promotion_app_author`` in promote.yml must accept exactly those
    two forms of the configured slug and reject anything else."""

    APP_LOGIN = "promoter[bot]"
    APP_SLUG = "promoter"

    def accepts(self, candidate: str) -> bool:
        function = _extract_bash_function(PROMOTE_WORKFLOW, "is_promotion_app_author")
        script = (
            "set -euo pipefail\n"
            f'APP_LOGIN="{self.APP_LOGIN}"\nAPP_SLUG="{self.APP_SLUG}"\n'
            + function
            + f'\nis_promotion_app_author "{candidate}"\n'
        )
        result = subprocess.run(["bash", "-c", script], capture_output=True, text=True)
        return result.returncode == 0

    def test_accepts_the_observed_rest_form(self):
        self.assertTrue(self.accepts("promoter[bot]"))

    def test_accepts_the_observed_graphql_form(self):
        self.assertTrue(self.accepts("app/promoter"))

    def test_rejects_an_unrelated_author(self):
        for candidate in ("someone-else", "app/someone-else", "promoter", "promoter[bot] "):
            with self.subTest(candidate=candidate):
                self.assertFalse(self.accepts(candidate))

    def test_fails_closed_on_an_empty_app_slug(self):
        # An empty APP_SLUG would make is_promotion_app_author wrongly
        # accept the bare GraphQL author "app/"; the token step's slug
        # output must be validated non-empty before the rule is defined.
        match = re.search(
            r'( *)if \[\[ -z "\$\{APP_SLUG\}" \]\]; then\n(?:.*\n)*?\1fi\n',
            PROMOTE_WORKFLOW,
        )
        self.assertIsNotNone(match, "empty-APP_SLUG guard not found in promote.yml")
        script = 'set -euo pipefail\nAPP_SLUG=""\n' + match.group(0)
        result = subprocess.run(["bash", "-c", script], capture_output=True, text=True)
        self.assertEqual(result.returncode, 1)
        self.assertIn("refusing to run without a configured App identity", result.stderr)


class PrecedingProvenanceLookupFailureTest(unittest.TestCase):
    """A failed provenance lookup must fail the run, not skip the rung.

    require_preceding_promotion() is invoked as
    `provenance="$(require_preceding_promotion ...)"`; its own
    `candidate_logins="$(gh pr list ...)"` and
    `candidate_login_lines="$(jq -r '.[]' ...)"` are a second layer of
    command substitution. Bash does not propagate `errexit` into that
    second layer unless `inherit_errexit` is set, so a `gh` or `jq`
    failure there must not silently read as zero candidates.
    """

    def run_open_stable(self, gh_body):
        shopt_line = _extract_line(PROMOTE_WORKFLOW, "shopt -s inherit_errexit")
        function = "\n".join(
            _extract_bash_function(PROMOTE_WORKFLOW, name)
            for name in ("is_promotion_app_author", "require_preceding_promotion",
                         "open_promotion")
        )
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "gh").write_text("#!/usr/bin/env bash\n" + gh_body + "\n")
            (root / "gh").chmod(0o755)
            script = (
                "set -euo pipefail\n"
                + shopt_line + "\n"
                'APP_LOGIN="promoter[bot]"\nAPP_SLUG="promoter"\nREPOSITORY="owner/repo"\n'
                f'branch_sha() {{ echo {"a" * 40}; }}\n'
                + function + "\nopen_promotion stable\n"
            )
            return subprocess.run(["bash", "-c", script], capture_output=True, text=True,
                                  cwd=REPOSITORY_ROOT,
                                  env={**os.environ, "PATH": f"{root}:{os.environ['PATH']}"})

    def test_failed_gh_lookup_fails_the_run(self):
        result = self.run_open_stable('echo "HTTP 502" >&2; exit 1')
        self.assertNotEqual(result.returncode, 0, result.stdout)

    def test_unparseable_lookup_fails_the_run(self):
        result = self.run_open_stable('echo "not json"')
        self.assertNotEqual(result.returncode, 0, result.stdout)


class SourceGateAppIdentityRuleTest(unittest.TestCase):
    """channel-merge-policy.yml derives the same two-form rule from the
    configured REST-form PROMOTION_APP_LOGIN; cover both observed forms
    and rejection of an unrelated author for its standalone copy."""

    PROMOTION_APP_LOGIN = "promoter[bot]"

    def accepts(self, candidate: str) -> bool:
        slug_line = _extract_line(SOURCE_GATE_WORKFLOW, "promotion_app_slug=")
        function = _extract_bash_function(SOURCE_GATE_WORKFLOW, "is_promotion_app_author")
        script = (
            "set -euo pipefail\n"
            f'PROMOTION_APP_LOGIN="{self.PROMOTION_APP_LOGIN}"\n'
            + slug_line
            + "\n"
            + function
            + f'\nis_promotion_app_author "{candidate}"\n'
        )
        result = subprocess.run(["bash", "-c", script], capture_output=True, text=True)
        return result.returncode == 0

    def test_accepts_the_observed_rest_form(self):
        self.assertTrue(self.accepts("promoter[bot]"))

    def test_accepts_the_observed_graphql_form(self):
        self.assertTrue(self.accepts("app/promoter"))

    def test_rejects_an_unrelated_author(self):
        for candidate in ("someone-else", "app/someone-else", "promoter"):
            with self.subTest(candidate=candidate):
                self.assertFalse(self.accepts(candidate))

    def run_malformed_login_guard(self, login: str):
        validation = re.search(
            r"( *)if \[\[ \"\$\{PROMOTION_APP_LOGIN\}\" != \?\*'\[bot\]' \]\]; then\n"
            r"(?:.*\n)*?\1fi\n",
            SOURCE_GATE_WORKFLOW,
        )
        self.assertIsNotNone(validation, "malformed-login guard not found in source-gate")
        script = (
            "set -euo pipefail\n"
            f'PROMOTION_APP_LOGIN="{login}"\n'
            + validation.group(0)
        )
        return subprocess.run(["bash", "-c", script], capture_output=True, text=True)

    def test_fails_closed_on_a_login_missing_the_bot_suffix(self):
        result = self.run_malformed_login_guard("promoter")
        self.assertEqual(result.returncode, 1)
        self.assertIn("must be the REST-form", result.stdout)

    def test_fails_closed_on_an_empty_slug(self):
        # "[bot]" alone satisfies a suffix-only check but derives an empty
        # slug, which would make is_promotion_app_author wrongly accept the
        # bare GraphQL author "app/"; the guard must reject it outright.
        result = self.run_malformed_login_guard("[bot]")
        self.assertEqual(result.returncode, 1)
        self.assertIn("must be the REST-form", result.stdout)


class NightlyMergeTest(unittest.TestCase):
    SHA = "d" * 40

    def run_merge_result(self, *, failed_check=None, merge_state="CLEAN", moved=False,
                          author="promoter[bot]"):
        function = (
            _extract_bash_function(PROMOTE_WORKFLOW, "is_promotion_app_author")
            + "\n"
            + _extract_bash_function(PROMOTE_WORKFLOW, "merge_unstable")
        )
        checks = [
            {"name": name, "conclusion": "FAILURE" if name == failed_check else "SUCCESS"}
            for name in ("merge-gate / unstable", "source-gate / unstable",
                         "dependency-review", "codeql (actions)",
                         "codeql (python)", "codeql (rust)")
        ]
        pr = {
            "author": {"login": author}, "baseRefName": "unstable",
            "baseRefOid": "b" * 40, "headRefName": "dev", "headRefOid": self.SHA,
            "isDraft": False, "mergeStateStatus": merge_state, "statusCheckRollup": checks,
        }
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "pr.json").write_text(json.dumps(pr))
            (root / "gh").write_text("""#!/usr/bin/env python3
import json, os, sys
from pathlib import Path
args = sys.argv[1:]
root = Path(os.environ["GH_FIXTURE"])
if args[:2] == ["pr", "list"]:
    print(1250 if "[0].number" in args[-1] else 1)
elif args[:2] == ["pr", "view"]:
    print((root / "pr.json").read_text())
elif args[:2] == ["api", "graphql"]:
    print(0)
elif args[:3] == ["api", "--method", "PUT"]:
    (root / "merged.json").write_text(json.dumps(args))
    print("true")
else:
    sys.exit("unexpected GitHub request: " + repr(args))
""")
            (root / "gh").chmod(0o755)
            live_head = "e" * 40 if moved else self.SHA
            script = (
                "set -euo pipefail\n"
                'APP_LOGIN="promoter[bot]"\nAPP_SLUG="promoter"\nREPOSITORY="owner/repo"\n'
                'REPOSITORY_OWNER="owner"\n'
                f'branch_sha() {{ if [[ "$1" == dev ]]; then echo {live_head}; '
                f'else echo {"b" * 40}; fi; }}\n'
                + function + "\nmerge_unstable\n"
            )
            result = subprocess.run(["bash", "-c", script], capture_output=True, text=True,
                                    env={**os.environ, "PATH": f"{root}:{os.environ['PATH']}",
                                         "GH_FIXTURE": str(root)})
            merged = root / "merged.json"
            merged_body = json.loads(merged.read_text()) if merged.exists() else None
            return result, merged_body

    def run_merge(self, *, failed_check=None, merge_state="CLEAN", moved=False,
                  author="promoter[bot]"):
        result, merged_body = self.run_merge_result(
            failed_check=failed_check, merge_state=merge_state, moved=moved, author=author
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        return merged_body

    def test_green_candidate_merges_without_an_owner_status(self):
        self.assertIn(f"sha={self.SHA}", self.run_merge())

    def test_an_unrelated_author_is_rejected_not_merged(self):
        result, merged_body = self.run_merge_result(author="someone-else")
        self.assertEqual(result.returncode, 1)
        self.assertIsNone(merged_body)
        self.assertIn("is not the expected App-created ready dev->unstable promotion",
                       result.stderr)

    def test_each_required_ci_failure_keeps_the_previous_nightly(self):
        for check in ("merge-gate / unstable", "source-gate / unstable", "dependency-review",
                      "codeql (actions)", "codeql (python)", "codeql (rust)"):
            with self.subTest(check=check):
                self.assertIsNone(self.run_merge(failed_check=check))

    def test_blocked_rules_or_a_moved_candidate_never_merge(self):
        self.assertIsNone(self.run_merge(merge_state="BLOCKED"))
        self.assertIsNone(self.run_merge(moved=True))


class CiVersionWorkflowContractTest(unittest.TestCase):
    def test_workflow_delegates_mode_selection_to_the_tested_router(self):
        self.assertIn("channel_ladder.py validation-mode", CI_WORKFLOW)
        self.assertEqual(CI_WORKFLOW.count('--mode "${validation_mode}"'), 4)
        self.assertNotIn("expected_target", CI_WORKFLOW)

    def test_event_specific_comparison_refs_remain_wired(self):
        for comparison in (
            '--base "${live_base}" --head HEAD --require-bump',
            '--base "${next_head}" --head HEAD',
            '--base "${push_base}" --head HEAD',
            "--base HEAD --head HEAD",
            # The main-push base is guarded: github.event.before is the
            # zero SHA on branch creation and unreachable after a
            # force-push, so the workflow falls back to HEAD^1 the same
            # way release.yml already does.
            'git cat-file -e "${push_base}^{commit}"',
        ):
            self.assertIn(comparison, CI_WORKFLOW)
        self.assertNotIn("origin/main", CI_WORKFLOW)

    def test_release_requires_a_cumulative_main_push_bump(self):
        self.assertIn("BEFORE_SHA: ${{ github.event.before || '' }}", RELEASE_WORKFLOW)
        self.assertRegex(
            RELEASE_WORKFLOW_FLAT,
            r"version_check\.py --mode cumulative\s+"
            r'--base \"\$\{base\}\" --head HEAD --require-bump',
        )


class SourceGateWorkflowContractTest(unittest.TestCase):
    def test_exact_direct_sources_are_embedded_in_the_base_workflow(self):
        for target, source in channel_ladder.SOURCE_FOR_TARGET.items():
            self.assertRegex(
                SOURCE_GATE_WORKFLOW,
                rf'{re.escape(target)}\)\s+expected_head="{re.escape(source)}"',
            )

    def test_source_gate_rebinds_to_live_pull_request_state(self):
        for live_field in (
            "live_base",
            "live_head",
            "live_head_sha",
            "live_head_repo",
            "live_author",
        ):
            self.assertIn(live_field, SOURCE_GATE_WORKFLOW)
        self.assertIn('if [[ "${duplicates}" != "1" ]]', SOURCE_GATE_WORKFLOW)
        self.assertEqual(SOURCE_GATE_WORKFLOW.count(".headRepository.nameWithOwner"), 2)

    def test_source_gate_requires_app_author_and_preceding_provenance(self):
        self.assertIn(
            "PROMOTION_APP_LOGIN: ${{ vars.PROMOTION_APP_LOGIN }}",
            SOURCE_GATE_WORKFLOW,
        )
        self.assertIn(
            'if ! is_promotion_app_author "${live_author}"; then',
            SOURCE_GATE_WORKFLOW,
        )
        self.assertIn('stable) preceding_head="dev"', SOURCE_GATE_WORKFLOW)
        self.assertIn('main)   preceding_head="unstable"', SOURCE_GATE_WORKFLOW)
        self.assertIn(".mergeCommit.oid ==", SOURCE_GATE_WORKFLOW)
        self.assertIn("${EVENT_HEAD_SHA}", SOURCE_GATE_WORKFLOW)

    def test_source_gate_rejects_a_misconfigured_app_login(self):
        self.assertIn("!= ?*'[bot]'", SOURCE_GATE_WORKFLOW)
        self.assertIn(
            "PROMOTION_APP_LOGIN must be the REST-form <slug>[bot] login with a non-empty slug",
            SOURCE_GATE_WORKFLOW,
        )

    def test_preceding_provenance_uses_the_app_identity_rule(self):
        self.assertIn(
            'if [[ -n "${candidate_login}" ]] && is_promotion_app_author "${candidate_login}"; then',
            SOURCE_GATE_WORKFLOW,
        )
        self.assertEqual(SOURCE_GATE_WORKFLOW.count("is_promotion_app_author"), 3)
        self.assertIn('if [[ "${provenance}" != "1" ]]', SOURCE_GATE_WORKFLOW)


class ReadinessRecorderContractTest(unittest.TestCase):
    def test_readiness_is_local_and_owner_authenticated(self):
        self.assertIn("authenticated_login", READINESS_RECORDER)
        self.assertIn("login != client.owner", READINESS_RECORDER)
        self.assertNotIn("github.token", READINESS_RECORDER)
        self.assertFalse(
            (REPOSITORY_ROOT / ".github/workflows/record-nightly-readiness.yml").exists()
        )

    def test_readiness_is_full_sha_bound_and_ci_gated(self):
        self.assertIn('FULL_SHA = re.compile(r"[0-9a-f]{40}")', READINESS_RECORDER)
        self.assertIn("candidate_sha != live_dev", READINESS_RECORDER)
        for required in (
            "merge-gate / dev",
            "codeql (actions)",
            "codeql (python)",
            "codeql (rust)",
        ):
            self.assertIn(required, READINESS_RECORDER)
        self.assertIn('f"repos/{self.repository}/statuses/{sha}"', READINESS_RECORDER)

    def test_readiness_never_accepts_or_uploads_a_rom(self):
        self.assertNotIn("rom_path", READINESS_RECORDER.lower())
        self.assertNotIn("upload-artifact", READINESS_RECORDER)
        self.assertNotIn("actions/checkout", READINESS_RECORDER)


if __name__ == "__main__":
    unittest.main()
