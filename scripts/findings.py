#!/usr/bin/env -S uv run --script
# agent-kit-sha256: e3fc59b10a6378f18abb233789ac3225f4e9faffac2ebab3ed6ce4431de44234
# /// script
# requires-python = ">=3.14"
# ///
# The interpreter is declared here, not chosen by the caller.
# ~/.claude/references/python-interpreter-contract.md is the rule and the reasoning.
"""Query and validate the findings ledger (``tasks/findings.md``).

The ledger is an **append-only log**; the work queue is derived from it here. A
finding's position in the file therefore carries no meaning, which is what lets a
run append wherever it happens to be writing without anyone having to file it "in
the right place".

Grouping is by ``Root`` only; findings without a root are singletons. A shared root cause
crosses area boundaries — two findings can share no file and sit in different
areas yet be one defect. Picking them up together means one interview instead of
two, and removes the case where fixing the second undoes the first.

The contract — field meanings, ranking, the decision discipline — is
``~/.claude/references/findings-ledger-contract.md``. **This script is deliberately
identical across projects.** Everything project-specific is read from the ledger
or the project manifest: the area vocabulary from the markdown header, or — for a
Controller-generated JSON export — from ``.project.json`` ``findings.areas``; the
governing decisions from the sibling ``decisions.md``. Nothing project-specific
may be added below.

Subcommands
-----------
``check``        validate every header and the sibling decisions ledger's ids;
                 exit 1 on any violation
``list``         print findings, optionally filtered
``summary``      print counts, who is waiting, and what is drainable
``next``         print the highest-ranked pickable cluster, the decisions governing it,
                 and separately the ones merely touching its files
``unclaim``      release this session's pick claims
``related``      print findings sharing an area or naming the same files
``file``         publish one new finding entry through the inbox spool
``merge-inbox``  fold published findings from the inbox into the ledger
``finalize-claims`` release prepared claims whose entries are proven in ``HEAD``
``decisions``    print human-facing blockers waiting on a human
``apply-answers`` fold answers back in and unblock what was decided
``answer``       publish one answer atomically through the answers spool
``commit-ledger`` commit an expected ledger snapshot by its exact bytes
``drain-status`` exit 0 if this repo's consumer lock is held, 1 otherwise
``set-header``  mutate selected fields of one finding header
``annotate``    append file contents to one finding entry
``close``       mark a finding handled and append its closing note atomically
``record-decision`` append decisions through the decisions ledger lock
``set-trailer`` set decision supersession references, adding the trailer where an
                 entry predates it, and refresh their covering receipt
``merge-driver`` git merge driver for the two ledgers (``%O %A %B %P``): compatible
                 edits and whole blocks merge, conflicts fall back to ``git merge-file``
``renumber-unpublished`` re-allocate colliding unpublished ids before replay
"""

# Built from agent-kit's src/findings/ by lib/findings_build.py: edit the modules there.
from __future__ import annotations

import argparse
import base64
import difflib
import errno
import fcntl
import functools
import hashlib
import itertools
import json
import os
import posixpath
import re
import shlex
import shutil
import signal
import stat
import subprocess
import sys
import tempfile
import time
from collections.abc import Callable, Collection, Iterator, Mapping
from contextlib import ExitStack, contextmanager, redirect_stdout, suppress
from dataclasses import dataclass, field, replace
from datetime import datetime, timezone
from enum import Enum, auto
from functools import cached_property
from pathlib import Path, PurePosixPath
from typing import Literal, NamedTuple, cast

# ==== src/findings/contract.py: Supervisor contract levels, shared error tuples and the ledger errors.

SUPERVISOR_CONTRACT_ENV = "FINDINGS_SUPERVISOR_CONTRACT"
# Malformed declarations fall back to the oldest gated behaviour, always safe for a declaring caller.
SUPERVISOR_CONTRACT_BASELINE = 1
# First level whose callers get impact-ranked cells and the new filing rules. Lower declared levels keep c57b00c behaviour.
IMPACT_QUEUE_CONTRACT_LEVEL = 2
# First level whose callers get the 2026-10-13 refusals and reports: repeated
# single-valued entry fields refused at admission, the out-of-diff admission bar in annotate and
# check, and writer success lines naming the ledger they wrote. Lower declared
# levels, including the supervisor's IMPACT_QUEUE_CONTRACT_LEVEL, keep the previous behaviour.
STRICT_REPORTING_CONTRACT_LEVEL = 3
ANSWERED_SPOOL_CONTRACT_LEVEL = 4
EFFECTIVE_FOLLOW_UP_CONTRACT_LEVEL = 5
# Level 6 gates the counts-line wording "human precondition" (was "Felix
# precondition"); lower declared levels keep the historical bytes.
HUMAN_WORDING_CONTRACT_LEVEL = 6
# Level 7 gates `next` excluding findings that another local branch or the upstream closed.
UNPUBLISHED_CLOSURE_CONTRACT_LEVEL = 7


def _parse_supervisor_contract_level(value: str | None) -> int | None:
    """Parse a declaration silently, falling back to the oldest declared level."""
    if value is None or value == "":
        return None
    if not value.isascii() or not value.isdecimal():
        return SUPERVISOR_CONTRACT_BASELINE
    # Accumulate digits so Python's decimal conversion limit cannot raise.
    level = 0
    for digit in value:
        level = level * 10 + ord(digit) - ord("0")
    return level or SUPERVISOR_CONTRACT_BASELINE


# Consume at import, before any child runs, so children and hooks stay undeclared.
_SUPERVISOR_CONTRACT_LEVEL = _parse_supervisor_contract_level(
    os.environ.pop(SUPERVISOR_CONTRACT_ENV, None)
)


def supervisor_contract_level() -> int | None:
    """Return the level a declaring caller (the drain supervisor) understands.

    None means undeclared: newest behaviour. Behaviour gated on this level keeps
    old behaviour for lower declared levels
    (references/python-interpreter-contract.md §7).
    """
    return _SUPERVISOR_CONTRACT_LEVEL


def _impact_queue_enabled() -> bool:
    """Keep level-1 writer behaviour while enabling the impact queue for new callers."""
    level = supervisor_contract_level()
    return level is None or level >= IMPACT_QUEUE_CONTRACT_LEVEL


def _strict_reporting_enabled() -> bool:
    """Keep lower-level writer behaviour while enabling strict reporting for new callers."""
    level = supervisor_contract_level()
    return level is None or level >= STRICT_REPORTING_CONTRACT_LEVEL


def _answered_spool_enabled() -> bool:
    """Keep lower-level waiting counts while showing published answers to new callers."""
    level = supervisor_contract_level()
    return level is None or level >= ANSWERED_SPOOL_CONTRACT_LEVEL


def _effective_follow_up_enabled() -> bool:
    """Keep historical ancestry and annotation admission for lower declared levels."""
    level = supervisor_contract_level()
    return level is None or level >= EFFECTIVE_FOLLOW_UP_CONTRACT_LEVEL


def _unpublished_closure_enabled() -> bool:
    """Keep lower-level selection while hiding closures not merged here from new callers."""
    level = supervisor_contract_level()
    return level is None or level >= UNPUBLISHED_CLOSURE_CONTRACT_LEVEL


# Named so the formatter cannot rewrite them. `ruff format` at target-version py314
# strips redundant parentheses from an explicit `except (A, B):` tuple literal, and
# the parenthesized form is what a pre-3.14 interpreter needs to parse this file
# (`d-20260830-26`). A name is a single expression with nothing to strip.
_READ_ERRORS = (OSError, UnicodeError)

# What json.loads raises on a document this tool did not write. RecursionError is
# the half that keeps being forgotten: a record nested past the interpreter's
# limit raises it instead of ValueError (`f-20260916-03`). A deliberate third
# spelling of the same fact — `drain_supervisor_paths.JSON_PARSE_ERRORS` and
# `leaf_terminal.py` carry the other two — because this file imports no
# supervisor module and must stay a single vendorable script.
_JSON_ERRORS = (ValueError, RecursionError)
_READ_JSON_ERRORS = _READ_ERRORS + _JSON_ERRORS
_MERGE_INTENT_ERRORS = _READ_ERRORS + _JSON_ERRORS + (KeyError, TypeError)


class LedgerError(Exception):
    pass


class LedgerReadRefused(LedgerError):
    """Committed ledger preservation could not be established."""


# ==== src/findings/workspace.py: Repository paths, the drain breadcrumb and probes of directory entries.

# Keep one failed breadcrumb report, including its final newline, within this
# fixed width so a helper cannot flood the drain's stderr. The beginning of the
# cause is retained because it is usually the useful part of the diagnostic.
DRAIN_BREADCRUMB_DIAGNOSTIC_MAX_CHARS = 4096
DRAIN_BREADCRUMB_FAILURE_MARKER = "breadcrumb not written:"
DRAIN_BREADCRUMB_TRUNCATION_MARKER = "... [truncated]"
_DRAIN_BREADCRUMB_ERRORS = (OSError, subprocess.SubprocessError)


def _probe_git_toplevel(*, cwd: Path | None = None) -> tuple[Path | None, str]:
    """Read-only `git rev-parse --show-toplevel` of the supplied directory or cwd.

    Never writes. Never falls back to ``__file__`` or cwd. The stderr string is
    what a verb prints inside ``REFUSING: not inside a git checkout (...)``.
    """
    git = shutil.which("git") or "/usr/bin/git"
    try:
        completed = subprocess.run(
            [git, "rev-parse", "--show-toplevel"],
            cwd=cwd,
            capture_output=True,
            text=True,
            check=False,
        )
    except OSError as exc:
        return None, str(exc)
    err = (completed.stderr or completed.stdout or "").strip()
    if completed.returncode != 0:
        return None, err or "git rev-parse --show-toplevel failed"
    text = completed.stdout.strip()
    if not text:
        return None, err or "git rev-parse --show-toplevel returned empty"
    return Path(text), ""

# Length is part of the cross-language protocol: `drain-findings.sh` truncates to
# the same width. Changing it here alone renames the lock for one side only.
DRAIN_LOCK_KEY_CHARS = 8


def _claude_home() -> Path:
    """The configuration root, derived exactly as `drain_supervisor_paths.claude_home()`."""
    return Path(os.environ.get("CLAUDE_CONFIG_DIR") or (Path.home() / ".claude"))


# Keyed by the RESOLVED PATH, not the basename. Two checkouts of one repo — a
# worktree, a /tmp clone — used to share one `drain-lock-<repo>` name, so a
# drain in either made a filer in the other believe its entry would be merged by
# a drain that reads a different ledger: the entry then waits in a spool with no
# consumer, silently. Liveness checking does not help, because the pid IS alive.
# The basename stays in the name so `rm ~/.claude/drain-lock-<repo>-*` still
# works and the file is still recognisable by eye.
# `drain-findings.sh` computes the same suffix and the two MUST agree —
# `test_drain_lock_name_matches_the_drain_script` proves it rather than trusting
# two implementations of one hash.
def _lock_for_root(root: Path) -> Path:
    """Consumer-lock path matching drain-lock-name.sh and RepoPaths.consumer_lock.

    Both use the same configuration root.
    """
    key = hashlib.sha256(str(root).encode()).hexdigest()[:DRAIN_LOCK_KEY_CHARS]
    return _claude_home() / f"drain-lock-{root.name}-{key}"


def _require_git_toplevel() -> Path:
    """Verb-time root. Exit 3 outside a checkout; never fall back."""
    root, err = _probe_git_toplevel()
    if root is None:
        print(f"REFUSING: not inside a git checkout ({err})", file=sys.stderr)
        raise SystemExit(3)
    return root


@dataclass(frozen=True)
class Workspace:
    """One checkout and the paths a command uses there unless its caller names others."""

    root: Path

    @property
    def ledger(self) -> Path:
        return self.root / "tasks" / "findings.md"

    @property
    def decisions(self) -> Path:
        return self.root / "tasks" / "decisions.md"

    @property
    def inbox(self) -> Path:
        """Git-ignored spool for findings filed through `file`.

        Separate atomically published files prevent two filing sessions from overwriting
        each other while the entry waits for its merge.
        """
        return self.root / "tasks" / "findings-inbox"

    @property
    def answers(self) -> Path:
        """Felix's answers to parked decisions.

        A separate spool because the two do opposite things: the inbox appends whole new
        entries, an answer *edits* an existing one. Same unique-name plus
        exclusive-publish discipline (`ln` in `/decide`, `os.link` here), same "drain
        applies it between clusters" timing, so an answer given mid-run re-enters that run.
        """
        return self.root / "tasks" / "findings-answers"


def _bounded_drain_breadcrumb_failure(context: str, cause: object = "") -> str:
    """Return one bounded, newline-terminated breadcrumb failure diagnostic."""
    diagnostic = context
    if cause:
        diagnostic += f": {cause}"
    if not diagnostic.endswith("\n"):
        diagnostic += "\n"
    if len(diagnostic) <= DRAIN_BREADCRUMB_DIAGNOSTIC_MAX_CHARS:
        return diagnostic
    suffix = DRAIN_BREADCRUMB_TRUNCATION_MARKER + "\n"
    available = DRAIN_BREADCRUMB_DIAGNOSTIC_MAX_CHARS - len(suffix)
    return diagnostic[:available] + suffix


def append_drain_breadcrumb(label: str, detail: str) -> None:
    step_file = os.environ.get("DRAIN_STEP_FILE")
    if not step_file:
        return
    library = os.environ.get(
        "DRAIN_BREADCRUMB_LIB",
        str(_claude_home() / "scripts" / "lib" / "drain-breadcrumb.sh"),
    )
    try:
        result = subprocess.run(
            [
                "bash",
                "-c",
                'source "$1" && drain_breadcrumb "$2" "$3"',
                "_",
                library,
                label,
                detail,
            ],
            check=True,
            capture_output=True,
            text=True,
        )
    except subprocess.CalledProcessError as exc:
        context = (
            f"{DRAIN_BREADCRUMB_FAILURE_MARKER} {step_file} "
            f"(helper {library}, exit {exc.returncode})"
        )
        sys.stderr.write(_bounded_drain_breadcrumb_failure(context, exc.stderr))
    except _DRAIN_BREADCRUMB_ERRORS as exc:
        context = (
            f"{DRAIN_BREADCRUMB_FAILURE_MARKER} {step_file} "
            f"(helper {library})"
        )
        sys.stderr.write(_bounded_drain_breadcrumb_failure(context, exc))
    else:
        if result.stderr:
            if DRAIN_BREADCRUMB_FAILURE_MARKER in result.stderr:
                context = (
                    f"{DRAIN_BREADCRUMB_FAILURE_MARKER} {step_file} "
                    f"(helper {library})"
                )
                sys.stderr.write(
                    _bounded_drain_breadcrumb_failure(
                        context,
                        result.stderr.replace(DRAIN_BREADCRUMB_FAILURE_MARKER, "", 1),
                    )
                )
            else:
                sys.stderr.write(result.stderr)


# A deliberate local copy of leaf_terminal.entry_state (decision d-20261004-01's
# predicate), because this file imports no supervisor module and must stay a
# single vendorable script; tests/test_leaf_terminal.py runs one matrix against
# both copies. After a failed read only a broken lookup refuses; an entry that
# appeared since the read keeps the absent answer it had at the read.
_ENTRY_PRESENT = "present"
_ENTRY_ABSENT = "absent"
_ENTRY_BROKEN = "broken"
_ENTRY_LOOKUP_ERRORS = (OSError, ValueError)


def _entry_state(path: Path) -> str:
    """Return presence, proven absence or broken lookup for a filesystem entry."""
    try:
        try:
            os.stat(path)
        except OSError:
            pass
        else:
            return _ENTRY_PRESENT
        try:
            os.lstat(path)
        except FileNotFoundError:
            ancestor = os.path.dirname(path) or "."
            while True:
                try:
                    os.lstat(ancestor)
                except FileNotFoundError:
                    parent = os.path.dirname(ancestor) or "."
                    if parent == ancestor:
                        return _ENTRY_BROKEN
                    ancestor = parent
                else:
                    return (_ENTRY_ABSENT if stat.S_ISDIR(os.stat(ancestor).st_mode)
                            else _ENTRY_BROKEN)
    except _ENTRY_LOOKUP_ERRORS:
        return _ENTRY_BROKEN
    return _ENTRY_BROKEN


def _entry_exists(path: Path, *, directory: bool = False) -> bool:
    """Present is True, proven absent is False; a broken lookup raises LedgerError.

    With ``directory=True`` a present directory must also open with
    ``os.scandir`` or ``LedgerError`` is raised; a present non-directory still
    answers True (kind handling stays with the caller).
    """
    state = _entry_state(path)
    if state == _ENTRY_ABSENT:
        return False
    if state == _ENTRY_BROKEN:
        raise LedgerError(
            f"{path} is a dangling link or cannot be looked up; "
            "repair or remove it by hand, then retry"
        )
    if directory and stat.S_ISDIR(os.stat(path).st_mode):
        try:
            with os.scandir(path) as entries:
                next(entries, None)
        except OSError as exc:
            raise LedgerError(
                f"{path} cannot be listed: {exc}; repair its permissions, then retry"
            ) from exc
    return True


def _errno_name(exc: OSError) -> str:
    """Return a stable errno label for filesystem diagnostics."""
    return (
        errno.errorcode.get(exc.errno, str(exc.errno))
        if exc.errno is not None
        else "unknown errno"
    )


# ==== src/findings/grammar.py: Constants and patterns of the ledger, decision, answer and claim formats.

# A Controller-enrolled checkout regenerates ``tasks/findings.md`` from its SQLite
# ledger as a fenced JSON payload rather than the ``###`` entry contract. That
# form is read-only here: the Controller owns every write to it.
PROJECT_MANIFEST_NAME = ".project.json"
CONTROLLER_EXPORT_MARKERS = (
    "Generated from the authoritative SQLite ledger",
    "findings-generation:",
)
# Impact-queue-level and undeclared callers honour markers only in the bounded
# preamble before the first ``## `` or ``### `` heading, so quoted markers cannot
# switch the parser. Level 1 retains whole-head detection byte-identically.
CONTROLLER_EXPORT_HEAD_CHARS = 4096
CONTROLLER_EXPORT_HEADING_RE = re.compile(r"^#{2,3} ", re.MULTILINE)
# The section every Controller finding reports: the export has no ``## `` headings.
CONTROLLER_EXPORT_SECTION = "controller-export"
CONTROLLER_JSON_FENCE_RE = re.compile(r"```json[ \t]*\n(?P<body>.*?)```", re.S)

STATUSES = frozenset({"open", "handled", "rejected"})
ENTRIES = frozenset({"inline", "lens", "build"})
ENTRY_RANK = {"inline": 0, "lens": 1, "build": 2}
IMPACT_RANK = {
    "security": 0,
    "data-loss": 0,
    "behaviour": 1,
    "unclassified": 2,
    "ux": 3,
    "tooling": 4,
}
IMPACT_CLASSES = frozenset(IMPACT_RANK) - {"unclassified"}

# One grammar for finding and decision ids, so the validators that reject a
# malformed one and the allocator that mints a new one cannot drift apart. The
# sequence has two digits up to 99 and grows without a leading zero after that,
# so a date never runs out of ids and each number has exactly one spelling.
ID_DATE_LEN = 8
ID_SEQ_MIN_DIGITS = 2
ID_SEQ_PATTERN = rf"(?:\d{{{ID_SEQ_MIN_DIGITS}}}|[1-9]\d{{{ID_SEQ_MIN_DIGITS},}})"
ID_BODY_PATTERN = rf"\d{{{ID_DATE_LEN}}}-{ID_SEQ_PATTERN}"
ID_RE = re.compile(rf"^f-(\d{{{ID_DATE_LEN}}})-{ID_SEQ_PATTERN}$")
DECISION_ID_RE = re.compile(rf"^d-{ID_BODY_PATTERN}$")
ENTRY_ID_RE = re.compile(rf"^[fd]-{ID_BODY_PATTERN}$")
# What a filing session writes into the spool instead of choosing an id. See
# `assign_pending_ids` for why choosing one itself cannot be made race-free.
PENDING_ID = "f-PENDING"
PENDING_DECISION_ID = "d-PENDING"
LEDGER_META_PREFIX = "<!-- ledger-meta "
LEDGER_META_SUFFIX = " -->"
LEDGER_META_VERSION = 1
MUTATION_RECEIPT_KIND = "mutation-receipt"
CITATION_CONTEXT_KIND = "citation-context"
RECEIPT_PLACEHOLDER = "<!-- ledger-meta receipt-placeholder -->"

MERGE_DRIVER_LEDGERS = {
    "tasks/findings.md": "findings",
    "tasks/decisions.md": "decisions",
}

SHA256_RE = re.compile(r"^[0-9a-f]{64}$")
# The decisions spool uses the same pending-token shape as the findings spool.
SLUG_RE = re.compile(r"^[a-z0-9]+(?:-[a-z0-9]+)*$")
HEADER_RE = re.compile(
    r"^\* \*\*ID:\*\* (?P<id>\S+) · "
    r"\*\*Status:\*\* (?P<status>\S+) · "
    r"\*\*Area:\*\* (?P<area>\S+) · "
    r"\*\*Root:\*\* (?P<root>\S+) · "
    r"\*\*Entry:\*\* (?P<entry>\S+) · "
    r"\*\*Blocked:\*\* (?P<blocked>\S+)\s*$"
)
HEADER_MARKER = "**ID:**"
ENTRY_MARKER = "### "
# Bold-label header keys in the form already used for Area vocabulary. Tooling
# areas is optional; a missing line means no finding is tooling.
_BOLD_LABEL_RE_TEMPLATE = r"\*\*{label}:\*\*(?P<body>.+?)(?:\n\n|\Z)"
VOCAB_RE = re.compile(_BOLD_LABEL_RE_TEMPLATE.format(label=r"Area vocabulary"), re.S)
TOOLING_AREAS_RE = re.compile(
    _BOLD_LABEL_RE_TEMPLATE.format(label=r"Tooling areas"), re.S
)

# `*`, `-` and `+` are all list bullets in Markdown. Detection and rendering
# must agree on the accepted bullet class or a gated entry can be reported as
# having no Sentry short-ID.
_BULLET = r"[*+-]"
TOP_LEVEL_FIELD_RE = re.compile(
    rf"^{_BULLET}[ \t]+\*\*(?P<name>[^*\n]+?):\*\*", re.MULTILINE
)
# These name one Sentry issue per bullet, so an entry may carry several.
REPEATABLE_ENTRY_FIELDS = frozenset({"Sentry", "Sentry-ref"})
FILED_FROM_RE = re.compile(
    rf"^[ \t]*{_BULLET}[ \t]+\*\*Filed from:\*\*[ \t]*\S.*$", re.MULTILINE
)
PROOF_BULLET_RE = re.compile(
    rf"^[ \t]*{_BULLET}[ \t]+\*\*Proof:\*\*", re.MULTILINE
)
BULLET_LINE_RE = re.compile(rf"^[ \t]*{_BULLET}[ \t]+\S")
CONTINUATION_LINE_RE = re.compile(r"^[ \t]+\S")
REJECTED_RE = re.compile(
    rf"^[ \t]*{_BULLET}[ \t]+\*\*Why rejected:\*\*[ \t]*(?P<reason>\S.*)",
    re.MULTILINE,
)
SENTRY_RE = re.compile(rf"^[ \t]*{_BULLET}[ \t]+\*\*Sentry:\*\*[ \t]*", re.MULTILINE)
SENTRY_ORIGIN_RE = re.compile(
    rf"^[ \t]*{_BULLET}[ \t]+\*\*Origin:\*\*[ \t]+sentry-intake[ \t]*$",
    re.MULTILINE,
)


def _body_is_sentry_origin(body: str) -> bool:
    """Return whether an unfenced body carries either Sentry-origin marker."""
    return (
        SENTRY_RE.search(body) is not None or SENTRY_ORIGIN_RE.search(body) is not None
    )


# A finding parked on Felix has to carry the brief that makes it answerable away
# from the session that parked it. Without this, answering days later means
# re-deriving an investigation that already happened — the same waste as
# restarting a crashed cluster instead of resuming it.
#
# All four use the shared `_BULLET` grammar rather than a hand-written `[*-]`.
# They carried their own copy until 2026-09-01, which silently rejected a
# CommonMark `+ ` bullet -- and because every locked mutation validates the
# whole ledger, one such entry would have refused every later write to it.
DECISION_BRIEF_RE = re.compile(
    rf"^[ \t]*{_BULLET}[ \t]+\*\*Decision:\*\*[ \t]*(?P<question>\S.*)",
    re.MULTILINE,
)
RECOMMEND_RE = re.compile(
    rf"^[ \t]*{_BULLET}[ \t]+\*\*Recommend:\*\*[ \t]*(?P<choice>\S.*)",
    re.MULTILINE,
)
# The parking session's id, so `/decide` can mine the transcript that holds the
# investigation instead of re-deriving it. Required by the contract and, until
# now, by nothing that checked.
SESSION_RE = re.compile(
    rf"^[ \t]*{_BULLET}[ \t]+\*\*Session:\*\*[ \t]*(?P<sid>\S.*)",
    re.MULTILINE,
)
# `Entry: build` was 691 of 1137 filed findings on 2026-09-09, 60 % of the queue,
# because the contract's "when uncertain, write `build`" costs nothing to assert
# and needs evidence to undo. The counter-pressure is the same shape as the
# product-impact gate below: a bullet the filing session has to write. Uncertainty
# that cannot name its design question is not a design question, it is an unread
# file, and the finding belongs at `inline` or `lens`.
#
# Filing-time only, deliberately. It is NOT part of `validate`, which
# `findings.py check` runs over the whole ledger and every project gate calls:
# 690 existing `build` entries across four repositories were filed before this
# rule and would redden every gate at once. The rule is about what a filer was
# asked, and no existing entry's filer was asked.
OPEN_QUESTION_RE = re.compile(
    rf"^[ \t]*{_BULLET}[ \t]+\*\*Open question:\*\*[ \t]*(?P<question>\S.*)",
    re.MULTILINE,
)
OPEN_QUESTION_REFUSAL = (
    "{where}: `Entry: build` needs an '**Open question:**' bullet naming the design "
    "question the plan has to answer. If the question cannot be written, file it as "
    "`inline` or `lens`."
)
IMPACT_CLASS_RE = re.compile(
    rf"^[ \t]*{_BULLET}[ \t]+\*\*Impact class:\*\*[ \t]*(?P<value>[^\n]*)$",
    re.MULTILINE,
)
FOLLOW_UP_RE = re.compile(
    rf"^[ \t]*{_BULLET}[ \t]+\*\*Follow-up of:\*\*[ \t]*(?P<ids>[^\n]*)$",
    re.MULTILINE,
)
EFFECTIVE_FOLLOW_UP_RE = re.compile(
    rf"^[ \t]*{_BULLET}[ \t]+\*\*Effective Follow-up of:\*\*[ \t]*(?P<ids>[^\n]*)$",
    re.MULTILINE,
)
EFFECTIVE_FOLLOW_UP_MARKER_RE = re.compile(
    rf"^[ \t]*{_BULLET}[ \t]+\*\*Effective Follow-up of\b",
)
OUTSIDE_DIFF_RE = re.compile(
    rf"^[ \t]*{_BULLET}[ \t]+\*\*Spotted outside diff:\*\*",
    re.MULTILINE,
)
FAILURE_SCENARIO_RE = re.compile(
    rf"^[ \t]*{_BULLET}[ \t]+\*\*Failure scenario:\*\*[ \t]*(?P<scenario>\S[^\n]*)$",
    re.MULTILINE,
)
# The gate that decides whether the question is Felix's at all: what does a user
# of the app see, get, pay or get promised differently depending on the answer?
# A technical question never parks, however consequential — the session holding
# the investigation is the one positioned to apply the optimal-long-term rule.
#
# This is enforced rather than merely written down because the failure mode is
# not a badly written park, it is a *well* written one. `f-20260824-21` parked a
# choice between npx, a devDependency and a hand-written allowlist behind a
# complete, well-argued brief; Felix: "This is purely technical stuff. I don't
# understand what you're talking about. I just enter your recommendations."
#
# Brief quality is not what makes a question his, so no amount of prose in the
# contract catches this — only a bullet the parking session has to write and
# cannot write honestly for a technical question.
PRODUCT_IMPACT_RE = re.compile(
    rf"^[ \t]*{_BULLET}[ \t]+\*\*Product impact:\*\*[ \t]*(?P<impact>\S.*)",
    re.MULTILINE,
)
# A bullet that exists and says nothing satisfies the letter of the gate while
# defeating its purpose, and the phrasings that do it are few and predictable:
# a run that has just been told it must name a product impact, and has none,
# writes exactly one of these. The validator cannot judge honesty and does not
# try -- it refuses the grossly vacuous forms, which is the difference between
# a gate an agent must think past and one it can type past.
VACUOUS_IMPACT_RE = re.compile(
    r"^(?:"
    r"[\s.,()\[\]\-–—…;:!?*_`\"']*"  # punctuation-only, e.g. "." or "--" or "()"
    r"|n/?a\b.*"
    r"|none\b.*"
    r"|nothing\b.*"
    r"|unknown\b.*"
    r"|tbd\b.*"
    r"|(?:no|zero)\s+(?:user|product|customer|visible|direct)\b.*"
    r"|no\s+impact\b.*"
    r"|no\s+(?:users?|teachers?|customers?|one)\b.*"
    r"|(?:purely|only|just)\s+(?:a\s+)?technical\b.*"
    r"|technical\s+(?:only|choice|decision)\b.*"
    r"|(?:this\s+)?(?:is\s+)?(?:a\s+)?technical\b.*"
    # Anchored at the START of the bullet, deliberately, where the sibling
    # matched them anywhere in it. Matching anywhere refuses a legitimate
    # CONTRAST -- "(a) no user-visible change; (b) the teacher sees a warning"
    # names a real product impact and is exactly the sentence this gate wants.
    # Refusing it is the harmful direction: the failure message tells the author
    # the question is technical and should be unparked, so an over-broad rule
    # here pushes a genuine product question off Felix's list.
    r"|(?:there\s+is\s+)?no\s+(?:user|product|customer)[- ]visible\b.*"
    r"|nothing\s+(?:a\s+)?users?\s+(?:can\s+)?(?:see|observe|notice)\b.*"
    r"|(?:this\s+(?:is|would\s+be)\s+)?invisible\s+to\s+(?:the\s+|every\s+|all\s+)?users?\b.*"
    r")$",
    re.IGNORECASE | re.DOTALL,
)
# Slugs naming the waits that depend on a human (any project owner, never one
# person by name). Answerable blockers carry a question; other `human-*` values
# name preconditions a human must clear. The `felix-*` spellings are the legacy
# form: still read and still accepted on write, though new entries use `human-*`.
# Remove LEGACY_* once no OPEN finding in agent-kit or any `[consumers]` ledger
# carries a `felix-*` blocker and no `[writer-tests.*]` fixture uses one.
HUMAN_DECISION = "human-decision"
LEGACY_FELIX_DECISION = "felix-decision"
ANSWERABLE_BLOCKERS = frozenset({HUMAN_DECISION, LEGACY_FELIX_DECISION})
PRECONDITION_PREFIXES = ("human-", "felix-")
# The `summary --json` contract. Versioned because the drain's preflight and
# the cross-repository view both read it from another process; a shape change
# that both ends learned to expect the way this one is spelled would otherwise
# be indistinguishable from a payload that merely happened to parse.
FINDINGS_SUMMARY_SCHEMA = "findings-summary/1"
DECIDED_MARKER = "**Decision made:**"


# The answer spool has a smaller header than the findings ledger. Reusing
# HEADER_RE would silently reject the actual answer shape; anchoring this grammar
# also keeps ids in prose or fenced examples from becoming answer targets.
ANSWER_ID_RE = re.compile(
    rf"^[ \t]*{_BULLET}[ \t]+\*\*ID:\*\*[ \t]+"
    rf"(?P<id>f-{ID_BODY_PATTERN})(?=[ \t]*(?:·|$))",
    re.MULTILINE,
)
DECISION_BULLET_RE = re.compile(
    rf"^[ \t]*{_BULLET}[ \t]+"
    rf"(?P<decision>{re.escape(DECIDED_MARKER)}.*)$",
    re.MULTILINE,
)


def _answer_evidence_marker(body: str) -> str | None:
    """Name answer-route-only evidence in ``body``, if it carries any."""
    if DECISION_BULLET_RE.search(body) is not None:
        return DECIDED_MARKER
    return None


# A thematic break may contain spaces between its three or more matching markers.
HRULE_RE = re.compile(r" {0,3}(?:(?:\*[ \t]*){3,}|(?:-[ \t]*){3,}|(?:_[ \t]*){3,})$")
BLOCKER_NONE = "none"
BLOCKER_ANSWERABLE = "answerable"
BLOCKER_PRECONDITION = "precondition"
BLOCKER_EXTERNAL = "external"
BLOCKER_CLASSES = frozenset(
    {
        BLOCKER_NONE,
        BLOCKER_ANSWERABLE,
        BLOCKER_PRECONDITION,
        BLOCKER_EXTERNAL,
    }
)


def classify_blocker(blocked: str) -> str:
    """Classify a blocker without enumerating future human-only preconditions."""
    if blocked == BLOCKER_NONE:
        blocker_class = BLOCKER_NONE
    elif blocked in ANSWERABLE_BLOCKERS:
        blocker_class = BLOCKER_ANSWERABLE
    elif blocked.startswith(PRECONDITION_PREFIXES):
        blocker_class = BLOCKER_PRECONDITION
    else:
        blocker_class = BLOCKER_EXTERNAL
    assert blocker_class in BLOCKER_CLASSES
    return blocker_class


# Any backtick-quoted token that looks like a path or a filename.
# Brackets and parentheses are in the class for Next.js App Router route groups and
# dynamic segments (`(dashboard)`, `[id]`, `[...slug]`): without them
# `frontend/web/src/app/(dashboard)/puzzle/page.tsx` matched NOTHING at all -- the
# scan stopped dead at the `(` and no shorter match could reach the closing
# backtick. Every route-group path in the ledger was invisible to the duplicate
# check and to decision matching, which is most of ChessRiddle's frontend surface.
PATH_RE = re.compile(r"`([A-Za-z0-9_./()\[\]-]*[A-Za-z0-9_)\]-])(?::[\d\-]+)?`")
FENCED_LINE_NUMBER_RE = re.compile(r":\d+(?:-\d+)?$")
FENCED_URL_RE = re.compile(r"^[A-Za-z][A-Za-z0-9+.-]*://")
FENCED_TOKEN_LEADING_CHARS = "\"'`([{<*"
FENCED_TOKEN_TRAILING_CHARS = "\"'`.,;:!?)]}>*"
DECISION_RE = re.compile(
    rf"^ {{0,3}}### (?P<id>d-{ID_BODY_PATTERN}) — (?P<question>.+)$"
)
# Pending headings are recognized separately until the locked allocator mints an id.
DECISION_PENDING_RE = re.compile(r"^ {0,3}### (?P<id>d-PENDING) — (?P<question>.+)$")
# Match the complete would-be owner token before validating it as a slug. Keeping
# punctuation and additional colons in that token prevents a malformed owner such
# as ``repo.slug:`` or ``repo:slug:`` from being reinterpreted at a valid suffix.
QUALIFIER_TOKEN_RE = r"[^\s`\"'“”‘’()\[\]{}<>,;|*–—]+"
QUALIFIER_LEFT_BOUNDARY_RE = r"(?<![^\s`\"'“”‘’()\[\]{}<>,;|*–—])"
QUALIFIED_DECISION_RE = re.compile(
    QUALIFIER_LEFT_BOUNDARY_RE + rf"(?:(?P<owner>{QUALIFIER_TOKEN_RE}):)?"
    rf"(?P<id>d-{ID_BODY_PATTERN})(?![A-Za-z0-9_-])"
)
QUALIFIED_FINDING_RE = re.compile(
    QUALIFIER_LEFT_BOUNDARY_RE + rf"(?:(?P<owner>{QUALIFIER_TOKEN_RE}):)?"
    rf"(?P<id>f-{ID_BODY_PATTERN})(?![A-Za-z0-9_-])"
)
INLINE_REFERENCE_RE = re.compile(
    r"\s*(?:(?:(?:[a-z0-9]+(?:-[a-z0-9]+)*):)?"
    rf"[df]-{ID_BODY_PATTERN}|-)\s*"
)
# Deliberately looser than the strict form above: it has to CATCH a near-miss
# so validation can reject it. Requiring a digit after `d-` excludes the format
# template in the decisions ledger's own header.
DECISION_MARKER_RE = re.compile(r"^ {0,3}#+\s*d-\d")
# Clause 1 of `tasks/decisions.md` requires every recorded decision to preserve
# the question, chosen option, rejected option, and reason. The ledger contains
# both bare and bulleted forms, and both punctuation forms are established in
# its existing entries.
DECISION_CLAUSE_ONE_FIELDS = ("Question", "Chosen", "Rejected", "Reason")
DECISION_FIELD_RE = {
    field: re.compile(
        rf"^[ \t]*(?:{_BULLET}[ \t]+)?\*\*{field}(?:\.|:)\*\*[ \t]*\S",
        re.MULTILINE,
    )
    for field in DECISION_CLAUSE_ONE_FIELDS
}
GOVERNS_RE = re.compile(r"\*\*Governs:\*\*(?P<ids>.+)")
DECISION_REFERENCE_PATTERN = (
    rf"(?:(?:[a-z0-9]+(?:-[a-z0-9]+)*):)?d-{ID_BODY_PATTERN}"
)
QUOTED_DECISION_REFERENCE_PATTERN = (
    rf"(?:`{DECISION_REFERENCE_PATTERN}`|{DECISION_REFERENCE_PATTERN})"
)
SUPERSEDED_BY_RE = re.compile(
    r"\*\*Superseded-by:\*\*[ \t]*"
    rf"(?P<refs>{QUOTED_DECISION_REFERENCE_PATTERN}"
    rf"(?:[ \t]*,[ \t]*{QUOTED_DECISION_REFERENCE_PATTERN})*|`-`|-)"
    r"[.,;:!?]?(?:\s*$|\s+·)"
)
# Deliberately looser than the strict form above: it has to CATCH a near-miss
# so validation can reject it. A trailer with an unparseable id must not vanish
# from the ledger's validation output just because it is not a link. The second
# branch catches a case-insensitive supersed-ish by-marker and a decision id
# inside one bold run, including a marker with the id inside the bold text.
SUPERSEDED_BY_MARKER_RE = re.compile(
    r"\*\*Superseded-by:\*\*"
    rf"|\*\*(?=[^*\n]*d-{ID_BODY_PATTERN}[^*\n]*\*\*)"
    r"[^*\n]*supersed(?:e|ed)?[- ]by\b[^*\n]*\*\*",
    re.IGNORECASE,
)
# Deliberately looser than the strict form below: it has to CATCH a near-miss
# so validation can reject it. Anchored at column 0 it would silently ignore an
# indented bullet, and the link would simply not exist with nothing said.
GOVERNED_BY_MARKER_RE = re.compile(r"^\s*[*-]\s+\*\*Governed-by:\*\*")
GOVERNED_BY_RE = re.compile(
    r"^\* \*\*Governed-by:\*\* "
    rf"(?P<ids>{DECISION_REFERENCE_PATTERN}"
    rf"(?:,\s*{DECISION_REFERENCE_PATTERN})*)\s*$"
)


# ==== src/findings/markdown.py: Fence-aware reading of ledger text: headings, entry spans and the header block.

_READ_ERRORS_LEDGER = (OSError, UnicodeError, LedgerError)


class FenceState(Enum):
    OUTSIDE = auto()
    DELIMITER = auto()
    CONTENT = auto()


def _fence_mask(lines: list[str]) -> list[FenceState]:
    """Classify each line as outside, a fence delimiter, or fenced content.

    The ledger documents its own header format in a fenced example. A full example
    including its ``###`` heading would otherwise be parsed as a real finding and
    collide with the entry it illustrates.

    An **unbalanced** fence is fatal rather than tolerated: it would mask every
    entry after it, and ``check`` would then report a smaller, valid-looking ledger
    while silently dropping findings out of the queue.
    """
    inside = False
    opened_at = 0
    fence_char = ""
    fence_length = 0
    mask: list[FenceState] = []
    for number, line in enumerate(lines, start=1):
        stripped = line.lstrip()
        # CommonMark allows ``` and ~~~, and a fence is only closed by one of the
        # same character. Toggling on any fence-looking line would let a ```-block
        # containing ~~~ (or the reverse) end early and expose its contents.
        opener = (
            "`"
            if stripped.startswith("```")
            else "~"
            if stripped.startswith("~~~")
            else ""
        )
        run_length = len(stripped) - len(stripped.lstrip(opener)) if opener else 0
        # A closing fence must be at least as long as the one that opened it.
        # Without the length test a four-backtick block QUOTING a three-backtick
        # one closes at the inner delimiter, and the rest of the outer block is
        # read as ledger structure — which is how a fenced ``###`` becomes a
        # second finding, the exact defect the mask exists to prevent.
        if opener and (
            not inside or (opener == fence_char and run_length >= fence_length)
        ):
            mask.append(FenceState.DELIMITER)
            if not inside:
                opened_at = number
                fence_char = opener
                fence_length = run_length
            inside = not inside
            continue
        mask.append(FenceState.CONTENT if inside else FenceState.OUTSIDE)
    if inside:
        raise LedgerError(
            f"unclosed code fence opened at line {opened_at} — everything after it "
            "would be masked, so the ledger would validate while hiding findings"
        )
    return mask


@dataclass(frozen=True, eq=False)
class LedgerText:
    """Ledger text read once, and the path that names it in messages.

    Each view is computed on first use and then shared, so no caller may change one.
    """

    path: Path
    text: str

    @cached_property
    def lines(self) -> list[str]:
        return self.text.splitlines()

    @cached_property
    def fence_states(self) -> list[FenceState]:
        return _fence_mask(self.lines)


def _mask_inline_code_spans(line: str) -> str:
    """Mask quoted marker text in complete inline code spans on one line.

    Backtick runs delimit spans only when their opening and closing lengths match.
    Process longer runs first so a double-backtick span containing single
    backticks is masked as one quoted span rather than split into inner spans.
    A span containing only a valid local or qualified ledger reference, or the
    ``-`` sentinel, stays visible because it can be part of an otherwise visible
    near-miss marker. Unclosed spans remain visible to the caller and never
    consume a later line.
    """
    masked = line
    run_lengths = sorted(
        {len(match.group()) for match in re.finditer(r"`+", line)}, reverse=True
    )
    for run_length in run_lengths:
        span = re.compile(
            rf"(?<!`)`{{{run_length}}}(?!`)[^\n]*?"
            rf"(?<!`)`{{{run_length}}}(?!`)"
        )

        def replace(match: re.Match[str], run_length: int = run_length) -> str:
            content = match.group()[run_length:-run_length]
            if INLINE_REFERENCE_RE.fullmatch(content):
                return match.group()
            return " " * len(match.group())

        masked = span.sub(replace, masked)
    return masked


def _ledger_header_text(lines: list[str], fence_states: list[FenceState]) -> str:
    """Unfenced ledger text before the first finding entry.

    The boundary is the first ``### ``, not the first ``## ``: the header
    legitimately uses ``## `` subsections to document the contract. Shared by
    every bold-label read so Area vocabulary and Tooling areas cannot drift onto
    different regions.
    """
    header: list[str] = []
    for line, fence_state in zip(lines, fence_states, strict=True):
        if fence_state is not FenceState.OUTSIDE:
            continue

        if line.startswith("### "):
            break
        header.append(line)
    return "\n".join(header) + "\n\n"


def _backticks_after_bold_label(
    header: str, pattern: re.Pattern[str]
) -> frozenset[str] | None:
    """Return the backtick-quoted tokens of one bold-label header line, if present."""
    match = pattern.search(header)
    if match is None:
        return None
    return frozenset(re.findall(r"`([^`]+)`", match.group("body")))


def load_vocabulary(lines: list[str], fence_states: list[FenceState]) -> frozenset[str]:
    """Read the closed area set from the ledger header.

    Bounded to the region before the first finding entry and outside fences, so a
    stray occurrence in a finding body cannot define the accepted vocabulary.
    """
    found = _backticks_after_bold_label(
        _ledger_header_text(lines, fence_states), VOCAB_RE
    )
    if found is None:
        raise LedgerError(
            "ledger header has no '**Area vocabulary:**' line before the first finding "
            "entry — the closed area set lives in the ledger, not in this script"
        )
    return found


def load_tooling_areas(
    lines: list[str], fence_states: list[FenceState]
) -> frozenset[str]:
    """Read ``**Tooling areas:**`` from the same header region as the vocabulary.

    Optional: a ledger without the line treats every finding as not tooling.
    """
    found = _backticks_after_bold_label(
        _ledger_header_text(lines, fence_states), TOOLING_AREAS_RE
    )
    return found if found is not None else frozenset()


def _controller_export_head(data: bytes) -> str:
    """Decode just the head a marker is honoured in from raw ledger bytes.

    UTF-8 needs at most four bytes per character; a character cut at the
    boundary is dropped, which no ASCII marker can be part of.
    """
    return data[: CONTROLLER_EXPORT_HEAD_CHARS * 4].decode("utf-8", errors="ignore")


def is_controller_export(text: str) -> bool:
    """True when a Controller marker occurs in the contract level's bounded head.

    Impact-queue-level and undeclared callers check only the preamble before the
    first ``## `` or ``### `` heading. Level 1 checks the whole bounded head,
    preserving its previous detection byte-identically.
    """
    head = text[:CONTROLLER_EXPORT_HEAD_CHARS]
    # Level 1 retains whole-head detection for byte-identical supervisor refusals.
    if _impact_queue_enabled():
        heading = CONTROLLER_EXPORT_HEADING_RE.search(head)
        if heading is not None:
            head = head[:heading.start()]
    return any(marker in head for marker in CONTROLLER_EXPORT_MARKERS)


def id_order(identifier: str) -> tuple[str, int, str]:
    """Sort key for ids in filing order: `-100` follows `-99`, not `-10`."""
    date_end = len("f-") + ID_DATE_LEN
    return identifier[:date_end], len(identifier), identifier


def header_ids(text: str) -> set[str]:
    """Every finding id `text` declares in a real, unfenced header line.

    **Deliberately not a bare id-pattern scan of the raw text.** Ids also
    appear in prose that cross-references them, in longer tokens that merely
    start like one, and in fenced examples that exist precisely to show the
    header format — none of which allocates anything. Counting those as taken
    lets a quoted `f-20260317-99` push the sequence past numbers nobody used.
    `parse` already decides what an id is by reading headers outside fences;
    this reads them the same way, so allocation and validation cannot drift apart.
    """
    _lines, headers, _orphans = _unfenced_header_matches(text)
    found: set[str] = set()
    for _heading_idx, _idx, match in headers:
        if ID_RE.match(match.group("id")):
            found.add(match.group("id"))
    return found


def _unfenced_header_matches(
    text: str, fence_states: list[FenceState] | None = None
) -> tuple[
    list[str],
    list[tuple[int, int, re.Match[str]]],
    list[tuple[int, re.Match[str]]],
]:
    """Return real headers, orphaned headers, and their source line indexes.

    A real header is found with the parser's forward lookahead: for an unfenced
    ``### `` heading, skip blank lines and inspect only the next line. A header
    that is not consumed by that lookahead is an orphan. Keeping this rule in one
    helper prevents allocation and merge accounting from accepting a header that
    the parser cannot turn into a finding.
    """
    lines = text.splitlines()
    if fence_states is None:
        fence_states = _fence_mask(lines)
    headers: list[tuple[int, int, re.Match[str]]] = []
    real_indexes: set[int] = set()
    heading_by_header: dict[int, int] = {}
    for idx, line in enumerate(lines):
        if fence_states[idx] is not FenceState.OUTSIDE or not line.startswith("### "):
            continue
        probe = idx + 1
        while probe < len(lines) and not lines[probe].strip():
            probe += 1
        if probe < len(lines) and (match := HEADER_RE.match(lines[probe])) is not None:
            real_indexes.add(probe)
            heading_by_header[probe] = idx

    orphans: list[tuple[int, re.Match[str]]] = []
    for idx, line in enumerate(lines):
        if fence_states[idx] is FenceState.CONTENT:
            continue
        match = HEADER_RE.match(line)
        if match is not None:
            if idx in real_indexes:
                headers.append((heading_by_header[idx], idx, match))
            else:
                orphans.append((idx, match))
    return lines, headers, orphans


def _find_entry_span(
    lines: list[str], fence_states: list[FenceState], header_index: int
) -> int:
    """Index one past the last body line of the entry whose header is at `header_index`.

    Stops at the next parser boundary or thematic break that is not inside a
    fence — a fenced snippet may legitimately contain a `### ` line — then backs
    over trailing blanks so an inserted bullet lands against the body, not after a
    gap.
    """
    end = len(lines)
    for index in range(header_index + 1, len(lines)):
        if fence_states[index] is not FenceState.OUTSIDE:
            continue
        if (
            lines[index].startswith("# ")
            or lines[index].startswith("## ")
            or lines[index].startswith(ENTRY_MARKER)
            or HRULE_RE.match(lines[index])
        ):
            end = index
            break
    while end > header_index + 1 and not lines[end - 1].strip():
        end -= 1
    return end


def _answer_target_spans(
    lines: list[str],
    fence_states: list[FenceState],
    ids: Collection[str],
) -> dict[str, tuple[int, int, re.Match[str]]]:
    """Locate answer targets with the same parser boundaries as the ledger."""
    wanted = set(ids)
    text = "\n".join(lines)
    _source, headers, _orphans = _unfenced_header_matches(text, fence_states)
    spans: dict[str, tuple[int, int, re.Match[str]]] = {}
    for _heading_index, header_index, match in headers:
        identifier = match.group("id")
        if identifier in wanted and identifier not in spans:
            spans[identifier] = (
                header_index,
                _find_entry_span(lines, fence_states, header_index),
                match,
            )
    return spans


def _decision_heading_matches(
    text: str,
    fence_states: list[FenceState] | None = None,
    *,
    include_pending: bool = False,
) -> tuple[list[str], list[tuple[int, re.Match[str]]]]:
    """Return real decision headings, optionally including pending headings."""
    lines = text.splitlines()
    mask = _fence_mask(lines) if fence_states is None else fence_states
    matches: list[tuple[int, re.Match[str]]] = []
    for index, line in enumerate(lines):
        if mask[index] is not FenceState.OUTSIDE:
            continue
        match = DECISION_RE.match(line)
        if match is None and include_pending:
            match = DECISION_PENDING_RE.match(line)
        if match is not None:
            matches.append((index, match))
    return lines, matches


def _decision_heading_locations(
    text: str, *, include_pending: bool = False
) -> tuple[list[str], list[tuple[int, int, re.Match[str]]]]:
    """Adapt decision headings to the shared pending-id allocator interface."""
    lines, matches = _decision_heading_matches(text, include_pending=include_pending)
    return lines, [(index, index, match) for index, match in matches]


def _with_final_newline(text: str, lines: list[str]) -> str:
    """Join changed lines while preserving the original file's newline policy."""
    joined = "\n".join(lines)
    return joined + ("\n" if text.endswith("\n") else "")


# ==== src/findings/paths.py: Which file a finding names, and which names two findings share.

# Suffixes that make a path-shaped token a real source file. `Finding.paths()` is
# deliberately loose -- it feeds a duplicate check where a spurious candidate costs
# one line of output -- so it also yields `React.memo` and `test.fixme`. That is
# harmless between findings and NOT harmless when matching decisions to a cluster:
# `React.memo` appears in most of ChessRiddle's frontend prose, so an unfiltered overlap
# would surface half the decision ledger and the mechanism would be ignored as noise.
# Rust's `.rs` suffix counts only under the impact-queue contract (level ≥ 2).
SOURCE_SUFFIXES = frozenset(
    {
        ".cjs",
        ".conf",
        ".css",
        ".dart",
        ".html",
        ".ini",
        ".js",
        ".json",
        ".jsx",
        ".lock",
        ".md",
        ".mjs",
        ".py",
        ".sh",
        ".sql",
        ".toml",
        ".ts",
        ".tsx",
        ".txt",
        ".yaml",
        ".yml",
    }
)


def scan_paths(body: list[str], body_fenced: list[bool], root: Path) -> set[str]:
    """Every path-shaped token anywhere in a ledger entry's body.

    Deliberately not restricted to the ``**Where:**`` bullet: a file named only
    in a ``**Defect:**`` or ``**Fix shape:**`` bullet is exactly the overlap a
    pre-filing duplicate check has to catch.

    Fenced tracebacks and snippets usually contain bare paths rather than
    backtick-quoted ones. Their slash requirement and repo-root check keep
    URL and version-number noise out while still making those paths visible.

    Shared by findings and decisions: matching the two by the files they name is
    the only linkage that works without one of them already knowing the other
    exists, which the hand-written ``Governs:`` / ``Governed-by:`` fields cannot.
    """
    out: set[str] = set()
    fenced_out: set[str] = set()
    for index, line in enumerate(body):
        is_fenced = index < len(body_fenced) and body_fenced[index]
        if not is_fenced:
            out.update(PATH_RE.findall(line))
            continue
        for raw_token in line.split():
            token = raw_token.lstrip(FENCED_TOKEN_LEADING_CHARS).rstrip(
                FENCED_TOKEN_TRAILING_CHARS
            )
            token = FENCED_LINE_NUMBER_RE.sub("", token)
            if "/" not in token or FENCED_URL_RE.match(token):
                continue
            candidate = Path(token)
            if candidate.is_absolute():
                try:
                    token = candidate.resolve().relative_to(root).as_posix()
                except ValueError:
                    continue
            fenced_out.add(token)
    return {p for p in out if "/" in p or "." in p} | fenced_out


# Filenames that the App Router assigns by convention, so dozens of unrelated files
# share each one. A basename match on these carries no information -- it says both
# entries touch *a* route, not the same route -- and the decisions it surfaced in
# testing were uniformly wrong. Bare basenames are excluded rather than denylisted
# case by case, because the ambiguity is a property of the framework, not of this repo.
# Full paths still identify one source file under the impact-queue contract.
AMBIGUOUS_BASENAMES = frozenset(
    f"{stem}{suffix}"
    for stem in (
        "default",
        "error",
        "global-error",
        "index",
        "layout",
        "loading",
        "not-found",
        "page",
        "page.test",
        "route",
        "template",
    )
    for suffix in (".ts", ".tsx", ".js", ".jsx")
)


# Files that are real sources without carrying a suffix.
EXTENSIONLESS_SOURCES = frozenset({"Dockerfile", "Makefile", "Procfile"})

# How many shared filenames to print beside an advisory match. Enough to show why the
# decision surfaced without turning one line into a paragraph; the reader opens the
# decision for the rest.
SHARED_FILES_SHOWN = 3


def _is_source_name(name: str) -> bool:
    if name in AMBIGUOUS_BASENAMES:
        return False
    if name in EXTENSIONLESS_SOURCES:
        return True
    suffix = PurePosixPath(name).suffix.lower()
    return suffix in SOURCE_SUFFIXES or (suffix == ".rs" and _impact_queue_enabled())


def source_file_keys(paths: set[str]) -> tuple[set[str], set[str]]:
    """Split a body's path tokens into (full paths, bare filenames).

    Kept apart because the two ledgers cite the same file at different depths: a
    finding writes ``frontend/web/src/.../usePuzzleSubmission.ts:739`` while a
    decision's prose writes ``usePuzzleSubmission.ts:284``. Collapsing everything to
    a basename connects that pair -- and also connects pairs that must NOT be
    connected. Measured on the live ledger: `backend/app/core/auth.py` and
    `backend/app/api/routes/auth.py` are two different files, and collapsing both to
    ``auth.py`` surfaced `d-20260822-14` for `f-20260821-28`, which it does not
    govern. So a basename is used only where a basename is all one side supplied.
    Bare framework-convention basenames never match. Under the impact-queue
    contract, full paths ending in one match only the identical full path.
    """
    full: set[str] = set()
    bare: set[str] = set()
    for path in paths:
        name = PurePosixPath(path).name
        convention_path = (
            _impact_queue_enabled() and "/" in path and name in AMBIGUOUS_BASENAMES
        )
        if not convention_path and not _is_source_name(name):
            continue
        if "/" in path:
            full.add(path)
        else:
            bare.add(name)
    return full, bare


def shared_source_files(
    left: tuple[set[str], set[str]], right: tuple[set[str], set[str]]
) -> set[str]:
    """The files both sides name, requiring a full match wherever both gave one."""
    left_full, left_bare = left
    right_full, right_bare = right
    shared = left_full & right_full
    left_names = {PurePosixPath(p).name for p in left_full}
    right_names = {PurePosixPath(p).name for p in right_full}
    shared |= left_bare & right_bare
    shared |= left_bare & right_names
    shared |= right_bare & left_names
    return shared


# ==== src/findings/model.py: Parsed findings and decisions, write expectations and claim records.

@dataclass
class Finding:
    id: str
    status: str
    area: str
    root: str
    entry: str
    blocked: str
    title: str
    section: str
    line: int
    body: list[str] = field(default_factory=list)
    body_fenced: list[bool] = field(default_factory=list)
    governed_by: set[str] = field(default_factory=set)
    # Set only for a finding read from a Controller export: it has no source-byte
    # slice of its own, so its ``list --raw`` identity is the digest of its
    # canonical JSON object instead.
    source_sha256: str | None = None

    @property
    def controller_export(self) -> bool:
        """Controller blockers are opaque wait keys; validation branches on this."""
        return self.source_sha256 is not None

    @property
    def pickable(self) -> bool:
        return (
            self.status == "open"
            and classify_blocker(self.blocked) == BLOCKER_NONE
        )

    @property
    def cluster_key(self) -> tuple[str, str]:
        """Return the raw Root relation.

        Queue ranking applies its two-carrier rule separately.
        """
        return ("root", self.root) if self.root != "-" else ("finding", self.id)

    def paths(self, root: Path) -> set[str]:
        """Every path-shaped token anywhere in the body, below ``root`` as a relative path."""
        return scan_paths(self.body, self.body_fenced, root)

    def impact_class(self, tooling_areas: Collection[str] = ()) -> tuple[str, bool]:
        """Return the effective impact class and whether its last bullet is explicit."""
        body = _unfenced_body(self)
        matches = list(IMPACT_CLASS_RE.finditer(body))
        if matches:
            return matches[-1].group("value").strip(), True
        if _body_is_sentry_origin(body):
            return "behaviour", False
        if self.area in tooling_areas:
            return "tooling", False
        return "unclassified", False

    def summary(self) -> str:
        """Two-line rendering: header facts, then the title."""
        flag = (
            f"  [{self.blocked}]"
            if classify_blocker(self.blocked) != BLOCKER_NONE
            else ""
        )
        root = f" root={self.root}" if self.root != "-" else ""
        return (
            f"{self.id}  {self.status:<8} {self.area:<20}{root} "
            f"entry={self.entry}{flag}\n    {self.title}"
        )


@dataclass
class Decision:
    id: str
    question: str
    governs: set[str]
    # Replacement references named by the trailer, empty while still current.
    superseded_by: str = ""
    # 1-based line of the heading. Only a duplicate-id report needs it, but it is
    # carried on the record rather than rescanned: a second scan is a second
    # parser, and the two drift the moment the heading format moves.
    line: int = 0
    body: list[str] = field(default_factory=list)
    body_fenced: list[bool] = field(default_factory=list)

    def paths(self, root: Path) -> set[str]:
        """Every path-shaped token anywhere in the decision's body, like `Finding.paths`."""
        return scan_paths(self.body, self.body_fenced, root)


@dataclass(frozen=True)
class FindingExpectation:
    """Captured semantic content that an additive ledger update must preserve."""

    identifier: str
    status: str
    area: str
    root: str
    entry: str
    blocked: str
    title: str
    body: tuple[str, ...]
    body_fenced: tuple[bool, ...]
    governed_by: frozenset[str]


@dataclass(frozen=True)
class DecisionExpectation:
    """Captured semantic content that an additive decision update must preserve."""

    identifier: str
    question: str
    governs: frozenset[str]
    superseded_by: str
    body: tuple[str, ...]
    body_fenced: tuple[bool, ...]


@dataclass(frozen=True)
class AnswerExpectation:
    """Header transition and one additional evidence block from apply-answers."""

    status: str
    blocked: str
    evidence: tuple[str, ...]
    previous_occurrences: int
    previous_line_occurrences: dict[str, int]
    kind: str = "decision"


class PublishLockBusyError(LedgerError):
    """The bounded publish fence did not become available."""


class LedgerDirtyError(LedgerError):
    """The consumer requested an answer-only commit over foreign ledger dirt."""


class LedgerSupersededError(LedgerError):
    """A foreign ledger commit superseded this command's saved replacement."""


class KeptAnswersClaimError(LedgerError):
    """An answers claim has an inconsistent durable effect and needs repair."""

    def __init__(self, claim: Path, ids: Collection[str]) -> None:
        self.claim = claim
        self.ids = tuple(sorted(set(ids)))
        super().__init__(
            f"answers claim {claim} has an inconsistent HEAD effect for "
            f"{', '.join(self.ids)}; kept for manual repair"
        )


class ManualRepairAnswersClaimError(LedgerError):
    """An answers claim was marked for repair while a consumer was starting."""

    def __init__(self, ids: Collection[str]) -> None:
        self.ids = tuple(sorted(set(ids)))
        super().__init__(
            "answers claim kept for manual repair: " + ",".join(self.ids)
        )


@dataclass
class LedgerCommitIntent:
    """One CLI command's semantic obligation for a replaced ledger."""

    command: str
    ledger: Path
    findings: Path
    decisions: Path
    subject: str = ""
    expected_head: str | None = None
    head_at_write: str | None = None
    identifiers: tuple[str, ...] = ()
    # Called with the findings and the decisions `LedgerSnapshot` in HEAD. The latter is
    # None when HEAD has no decisions ledger.
    postcondition: Callable[..., bool] | None = None
    replaced: bool = False
    written_bytes: bytes | None = None
    companion: Path | None = None
    companion_bytes: bytes | None = None
    claim: Path | None = None
    finalize: Callable[[], str] | None = None
    provisional: tuple[str, ...] = ()
    allocation_lock: Path | None = None


@dataclass(frozen=True)
class LedgerCommitResult:
    """Whether a ledger commit obligation was proven durable."""

    durable: bool
    cause: str = ""
    # A branch ref can be durable even when index refresh or the final
    # postcondition read fails. Keep that head so callers never describe the
    # created commit as absent or retry it into a second commit.
    durable_head: str = ""
    phase: str = "before-update-ref"


@dataclass(frozen=True)
class InboxClaimIntent:
    """The validated durable state of one claimed batch of filed findings."""

    phase: str
    claimed: tuple[Path, ...] = ()
    ids: list[str] = field(default_factory=list)
    # None marks a record written before the field existed.
    receipt_ids: dict[str, str | dict[str, str]] | None = None
    fixed: set[str] | None = None
    provisional_ids: dict[str, set[str]] | None = None
    refused: bool = False
    # Fields this kind does not interpret, written back as they were read.
    carried: dict[str, object] = field(default_factory=dict)

    @property
    def receipts(self) -> dict[str, str | dict[str, str]]:
        return self.receipt_ids or {}

    def payload(self) -> dict[str, object]:
        """The on-disk record."""
        payload = {**self.carried, "phase": self.phase, "ids": sorted(self.ids)}
        if self.receipt_ids is not None:
            payload["receipt_ids"] = self.receipt_ids
        if self.fixed is not None:
            payload["fixed"] = sorted(self.fixed)
        if self.provisional_ids is not None:
            payload["provisional_ids"] = {
                name: sorted(identifiers)
                for name, identifiers in self.provisional_ids.items()
            }
        if self.refused:
            payload["refused"] = True
        return payload


@dataclass(frozen=True)
class AnswersClaimIntent:
    """The validated durable state of one claimed batch of answers."""

    phase: str
    claimed: tuple[Path, ...] = ()
    ids: list[str] = field(default_factory=list)
    # None marks a record written before answer effects were recorded.
    files: dict[str, dict[str, object]] | None = None
    quarantined: dict[str, str] = field(default_factory=dict)
    manual_repair: bool = False
    # Recorded files whose bytes cannot be read and that no quarantine names yet.
    unreadable: tuple[str, ...] = ()
    # Fields this kind does not interpret, written back as they were read.
    carried: dict[str, object] = field(default_factory=dict)

    def payload(self) -> dict[str, object]:
        """The on-disk record."""
        payload = {**self.carried, "phase": self.phase, "ids": sorted(self.ids)}
        if self.files is not None:
            payload["files"] = self.files
        if self.quarantined:
            payload["quarantined"] = self.quarantined
        if self.manual_repair:
            payload["manual_repair"] = True
        return payload


@dataclass(frozen=True)
class Reconciliation:
    """The outcome of classifying a prepared inbox or answers claim."""

    absent: list[Path]
    receipt_names: dict[str, str]
    fixed: set[str]
    released: bool
    replay: bool = False
    refused: bool = False
    provisional_ids: dict[str, set[str]] = field(default_factory=dict)


def _unfenced_body(entry: Finding) -> str:
    """The entry's prose with fenced blocks removed.

    A decision id inside a fenced example is an illustration, not a citation. Reading
    one as a citation promotes an unrelated decision into the binding block, which is
    the one place in this output that must not be guessed at.
    """
    return "\n".join(
        line
        for index, line in enumerate(entry.body)
        if not (index < len(entry.body_fenced) and entry.body_fenced[index])
    )


def _unfenced_text(text: str) -> str:
    """Return raw text with fenced lines removed before marker checks."""
    lines = text.splitlines()
    return chr(10).join(
        line
        for line, fence_state in zip(lines, _fence_mask(lines), strict=True)
        if fence_state is FenceState.OUTSIDE
    )


# ==== src/findings/context.py: The state of one running command.

@dataclass
class CommandContext:
    """What one command knows about its invocation and holds until it ends.

    `main` builds it and every function that depends on it takes it as its first argument.
    A default context is an in-process call that owes no ledger commit: it finalises
    claims at once and reads the ledgers without the rollback guard.
    """

    workspace: Workspace
    # Which paths the caller named instead of taking the workspace's own.
    explicit_ledger: bool = False
    explicit_decisions: bool = False
    explicit_inbox: bool = False
    # The kind of each ledger whose reads must not be behind HEAD. Only a command that
    # persists something has any.
    guarded_ledgers: Mapping[Path, str] = field(default_factory=dict)
    # The commit the command owes once it has replaced its ledger.
    intent: LedgerCommitIntent | None = None
    # Ledger locks whose release waits for that commit.
    deferred_locks: set[str] = field(default_factory=set)
    # The registry of the clone-wide id fence, while this command is inside that fence.
    id_reservations: Path | None = None
    # `main` releases the shared consumer lock. Otherwise the merge that took it does.
    keep_consumer_lock: bool = False
    consumer_lock_fd: int | None = None

    @property
    def explicit_allocation_paths(self) -> bool:
        """Explicit ledgers keep their own write protocol, outside the clone-wide id fence."""
        return self.explicit_ledger or self.explicit_decisions


# ==== src/findings/gitio.py: Git reads for ledger commands, and paths relative to the repository.

TREE_LEDGER_SYMLINK_LIMIT = 16


def _git_common_directory(root: Path, purpose: str) -> Path:
    """Resolve the shared Git directory with the caller's failure diagnostic."""
    try:
        common = _git_for_ledger(
            root, "rev-parse", "--path-format=absolute", "--git-common-dir"
        )
    except OSError as exc:
        raise LedgerError(f"{purpose}: {exc}") from exc
    if common.returncode != 0:
        raise LedgerError(f"{purpose}: {_git_failure_detail(common)}")
    common_text = common.stdout.strip()
    if not common_text:
        raise LedgerError(
            f"{purpose}: "
            "git rev-parse --git-common-dir returned an empty path"
        )
    common_dir = Path(common_text)
    if not common_dir.is_absolute():
        common_dir = root / common_dir
    return common_dir.resolve()


def _allocation_git(root: Path, *arguments: str) -> subprocess.CompletedProcess[str]:
    """Translate Git inspection failures without returning a partial id union."""
    inspection = " ".join(arguments)
    try:
        result = _git_for_ledger(root, *arguments)
    except (OSError, UnicodeError) as exc:
        raise LedgerError(f"could not inspect {root}: git {inspection}: {exc}") from exc
    if result.returncode != 0:
        raise LedgerError(
            f"could not inspect {root}: git {inspection}: {_git_failure_detail(result)}"
        )
    return result


def _resolved_repo_path(path: Path) -> Path:
    """Resolve a caller path before comparing it with the repository root."""
    try:
        return path.resolve()
    except (OSError, RuntimeError) as exc:
        raise LedgerError(f"could not resolve path {path}: {exc}") from exc


def _canonical_ledger_path(path: Path) -> Path:
    """Resolve one ledger path and refuse files with another hard-link name."""
    resolved = _resolved_repo_path(path)
    try:
        details = resolved.stat()
    except FileNotFoundError as exc:
        if _entry_state(path) != _ENTRY_BROKEN:
            return resolved
        raise LedgerError(
            f"could not inspect ledger path {path}: it is a dangling link or cannot be looked up "
            f"(resolves to {resolved}); repair or remove it by hand, then retry"
        ) from exc
    except OSError as exc:
        raise LedgerError(f"could not inspect ledger path {resolved}: {exc}") from exc
    if stat.S_ISREG(details.st_mode) and details.st_nlink > 1:
        raise LedgerError(
            f"ledger {resolved} is a hard-linked alias; a ledger must have exactly one name"
        )
    return resolved


def _repo_relative(path: Path, root: Path) -> str:
    return path.relative_to(root).as_posix()


def _resolve_head(root: Path) -> str:
    result = _git_for_ledger(root, "rev-parse", "--verify", "-q", "HEAD^{commit}")
    if result.returncode != 0:
        raise LedgerError(f"could not resolve HEAD: {_git_failure_detail(result)}")
    commit = result.stdout.strip()
    if not commit:
        raise LedgerError("could not resolve HEAD: git returned an empty commit id")
    return commit


# Git's tree mode for a symbolic link.
GIT_SYMLINK_MODE = "120000"

LEDGER_BLOB_READ_FAILURE_CAUSE = "stored-blob-read-failed"
LEDGER_BLOB_BYTES_MISMATCH_CAUSE = "exact-byte-mismatch"


def _git_for_ledger(
    root: Path, *arguments: str, stdin: str | None = None
) -> subprocess.CompletedProcess[str]:
    """Run one non-interactive git operation for the commit helper."""
    git = shutil.which("git") or "/usr/bin/git"
    return subprocess.run(
        [git, *arguments],
        cwd=root,
        input=stdin,
        capture_output=True,
        text=True,
        check=False,
    )


def _git_for_ledger_bytes(
    root: Path, *arguments: str
) -> subprocess.CompletedProcess[bytes]:
    """Run one git operation while preserving binary stdout and stderr."""
    git = shutil.which("git") or "/usr/bin/git"
    return subprocess.run(
        [git, *arguments],
        cwd=root,
        capture_output=True,
        text=False,
        check=False,
    )


def _git_for_ledger_env(
    root: Path,
    environment: dict[str, str],
    *arguments: str,
    stdin: bytes | str | None = None,
    start_new_session: bool = False,
) -> subprocess.CompletedProcess[str]:
    """Run git with an explicit child environment and optional session isolation."""
    git = shutil.which("git") or "/usr/bin/git"
    text_input = isinstance(stdin, str) or stdin is None
    return subprocess.run(
        [git, *arguments],
        cwd=root,
        env=environment,
        start_new_session=start_new_session,
        input=stdin,
        capture_output=True,
        text=text_input,
        check=False,
    )


def _git_failure_detail(result: subprocess.CompletedProcess[str]) -> str:
    detail = (result.stderr or result.stdout).strip().replace("\n", "; ")
    return detail or f"git exited {result.returncode} without a diagnostic"


def _head_file_mode(root: Path, commit: str, relative: str) -> str:
    entry = _head_file_blob_entry(root, commit, relative, strict=False)
    if entry is None:
        raise LedgerError(f"ledger path {relative} is not tracked in HEAD")
    return entry[0]


def _head_file_blob(
    root: Path, commit: str, relative: str, *, strict: bool = False,
) -> str | None:
    """Share path-to-blob lookup, preserving the commit helper's tolerant parser.

    By default, return the blob of the tree entry at ``relative`` itself, so a
    symlink returns its own blob. With ``strict=True``, follow ``120000`` symlink
    entries for at most ``TREE_LEDGER_SYMLINK_LIMIT`` links and return the target
    file's blob. Raise ``LedgerError`` for a dangling link, a target that leaves
    the tree, or a chain exceeding the limit. Return ``None`` when ``relative``
    is absent.
    """
    followed = 0
    while True:
        entry = _head_file_blob_entry(root, commit, relative, strict=strict)
        if entry is None:
            if followed:
                raise LedgerError(f"dangling ledger symlink in {root} {commit}:{relative}")
            return None
        mode, blob = entry
        if not strict or mode != GIT_SYMLINK_MODE:
            return blob
        if followed >= TREE_LEDGER_SYMLINK_LIMIT:
            raise LedgerError(
                f"ledger symlink chain exceeds {TREE_LEDGER_SYMLINK_LIMIT} links "
                f"in {root} {commit}:{relative}"
            )
        target = _allocation_git(root, "cat-file", "blob", blob).stdout
        resolved = posixpath.normpath(posixpath.join(posixpath.dirname(relative), target))
        if not target or resolved.startswith("/") or resolved == ".." or resolved.startswith("../"):
            raise LedgerError(f"ledger symlink leaves tree in {root} {commit}:{relative}: {target!r}")
        relative = resolved
        followed += 1


def _head_file_blob_entry(
    root: Path, commit: str, relative: str, *, strict: bool,
) -> tuple[str, str] | None:
    result = (
        _allocation_git(root, "ls-tree", commit, "-z", "--", relative)
        if strict else _git_for_ledger(root, "ls-tree", commit, "-z", "--", relative)
    )
    if result.returncode != 0:
        raise LedgerError(f"could not inspect HEAD tree: {_git_failure_detail(result)}")
    for record in result.stdout.split("\0"):
        if not record:
            continue
        metadata, separator, actual_path = record.partition("\t")
        fields = metadata.split()
        if len(fields) != 3 or not separator:
            if strict:
                raise LedgerError(f"could not inspect {root} {commit}:{relative}: malformed tree entry")
            continue
        if actual_path == relative:
            if strict and fields[1] != "blob":
                raise LedgerError(f"could not read {root} {commit}:{relative}: not a ledger blob")
            return fields[0], fields[2]
    return None


# ==== src/findings/metadata.py: Digests and the receipt comments embedded in the ledgers.

@dataclass(frozen=True)
class LedgerMeta:
    line: int
    data: dict[str, object]


class DuplicateLedgerMetadataKey(ValueError):
    """A ledger metadata object repeated one JSON key."""


@dataclass(frozen=True)
class CitationOccurrence:
    source: str
    entry: str
    cited_id: str
    owner: str | None
    line: int
    line_text: str
    occurrence: int


def _sha256_bytes(value: bytes) -> str:
    return hashlib.sha256(value).hexdigest()


def _sha256_text(value: str) -> str:
    return _sha256_bytes(value.encode("utf-8"))


def _metadata_line(data: dict[str, object]) -> str:
    return LEDGER_META_PREFIX + json.dumps(
        data, ensure_ascii=True, sort_keys=True, separators=(",", ":")
    ) + LEDGER_META_SUFFIX


def _metadata_object(pairs: list[tuple[str, object]]) -> dict[str, object]:
    """Build a metadata object while rejecting ambiguous duplicate JSON keys."""
    data: dict[str, object] = {}
    for key, value in pairs:
        if key in data:
            raise DuplicateLedgerMetadataKey
        data[key] = value
    return data


def _has_ledger_meta_comment(line: str) -> bool:
    """Recognize reserved metadata comment syntax without banning prose names."""
    marker = line.find("<!--")
    if marker < 0:
        return False
    remainder = line[marker + 4 :].lstrip()
    name = "ledger-meta"
    return remainder.startswith(name) and (
        len(remainder) == len(name)
        or not (remainder[len(name)].isalnum() or remainder[len(name)] in "_-")
    )


def _mutation_operation(data: dict[str, object]) -> str:
    """Share the operation identity between receipt admission and refresh."""
    options = cast(dict[str, object], data["options"])
    source = (
        {"command": data["command"], "request_id_sha256": data["request_id_sha256"]}
        if data["request_id_sha256"] is not None
        else {
            "command": data["command"], "target": data["target"],
            "input_sha256": data["input_sha256"], "section": options["section"],
        }
    )
    if data["command"] == "set-header" and data["request_id_sha256"] is None:
        source["headers"] = options["headers"]
    return _sha256_text(json.dumps(source, sort_keys=True, separators=(",", ":")))


def _metadata_schema_issues(meta: LedgerMeta, path: Path) -> list[str]:
    data = meta.data
    where = f"{path}:{meta.line}: ledger-meta"
    kind = data.get("kind")
    version = data.get("v")
    if type(version) is not int or version != LEDGER_META_VERSION:
        return [f"{where}: invalid field 'v' (expected {LEDGER_META_VERSION})"]
    common = {"v", "kind"}
    if kind == MUTATION_RECEIPT_KIND:
        command = data.get("command")
        expected = common | {
            "command", "operation", "request_id_sha256", "target",
            "input_sha256", "options", "results", "effect_lines",
            "effect_sha256",
        }
        if command in ("close", "set-header"):
            expected |= {"header_sha256", "header_status"}
        issues: list[str] = []
        if set(data) != expected:
            issues.append(
                f"{where}: invalid fields for kind {kind}: "
                f"{sorted(set(data) ^ expected)}"
            )
        if not isinstance(command, str) or command not in (
            "annotate", "record-decision", "close", "set-header"
        ):
            issues.append(f"{where}: invalid field 'command'")
        for field_name in ("operation", "input_sha256", "effect_sha256"):
            value = data.get(field_name)
            if not isinstance(value, str) or SHA256_RE.fullmatch(value) is None:
                issues.append(f"{where}: invalid field {field_name!r}")
        request_hash = data.get("request_id_sha256")
        if request_hash is not None and (
            not isinstance(request_hash, str)
            or SHA256_RE.fullmatch(request_hash) is None
        ):
            issues.append(f"{where}: invalid field 'request_id_sha256'")
        if not isinstance(data.get("target"), str):
            issues.append(f"{where}: invalid field 'target'")
        if command in ("close", "set-header"):
            header_hash = data.get("header_sha256")
            if not isinstance(header_hash, str) or SHA256_RE.fullmatch(header_hash) is None:
                issues.append(f"{where}: invalid field 'header_sha256'")
            header_status = data.get("header_status")
            if not isinstance(header_status, str) or header_status not in STATUSES:
                issues.append(f"{where}: invalid field 'header_status'")
        options = data.get("options")
        option_fields = {"section", "headers"} if command == "set-header" else {"section"}
        if not isinstance(options, dict) or set(options) != option_fields:
            issues.append(f"{where}: invalid field 'options'")
        elif options["section"] is not None and not isinstance(options["section"], str):
            issues.append(f"{where}: invalid field 'options.section'")
        if command == "set-header" and isinstance(options, dict):
            headers = options.get("headers")
            if (
                options.get("section") is not None
                or not isinstance(headers, dict)
                or not headers
                or not set(headers) <= {"Status", "Blocked", "Root", "Entry"}
            ):
                issues.append(f"{where}: invalid field 'options.headers'")
            else:
                for field, value in headers.items():
                    try:
                        if not isinstance(value, str):
                            raise LedgerError("invalid header value")
                        _checked_header_value(field, value)
                    except LedgerError:
                        issues.append(f"{where}: invalid field 'options.headers.{field}'")
        results = data.get("results")
        results_invalid = (
            not isinstance(results, list)
            or not results
            or not all(isinstance(value, str) for value in results)
        )
        if isinstance(results, list) and results:
            if command == "annotate":
                results_invalid = results_invalid or not all(
                    isinstance(value, str) and ID_RE.fullmatch(value)
                    for value in results
                )
            elif command == "record-decision":
                results_invalid = results_invalid or not all(
                    isinstance(value, str)
                    and DECISION_RE.fullmatch(f"### {value} — x")
                    for value in results
                )
        if results_invalid:
            issues.append(f"{where}: invalid field 'results'")
        effect_lines = data.get("effect_lines")
        if (
            not isinstance(effect_lines, int)
            or isinstance(effect_lines, bool)
            or effect_lines <= 0
        ):
            issues.append(f"{where}: invalid field 'effect_lines'")
        if not issues:
            expected_operation = _mutation_operation(data)
            if data["operation"] != expected_operation:
                issues.append(f"{where}: invalid field 'operation'")
        return issues
    if kind == CITATION_CONTEXT_KIND:
        base = common | {
            "source", "entry", "cited", "line_sha256", "occurrence", "status"
        }
        status = data.get("status")
        expected = base | (
            {"owner"} if status == "external" else {"corrections", "reason"}
        )
        issues = []
        if set(data) != expected:
            issues.append(
                f"{where}: invalid fields for kind {kind}: "
                f"{sorted(set(data) ^ expected)}"
            )
        source = data.get("source")
        if not isinstance(source, str) or source not in ("findings", "decisions"):
            issues.append(f"{where}: invalid field 'source'")
        entry = data.get("entry")
        if not isinstance(entry, str) or ENTRY_ID_RE.fullmatch(entry) is None:
            issues.append(f"{where}: invalid field 'entry'")
        cited = data.get("cited")
        if not isinstance(cited, str) or DECISION_ID_RE.fullmatch(cited) is None:
            issues.append(f"{where}: invalid field 'cited'")
        line_hash = data.get("line_sha256")
        if not isinstance(line_hash, str) or SHA256_RE.fullmatch(line_hash) is None:
            issues.append(f"{where}: invalid field 'line_sha256'")
        occurrence = data.get("occurrence")
        if (
            not isinstance(occurrence, int)
            or isinstance(occurrence, bool)
            or occurrence <= 0
        ):
            issues.append(f"{where}: invalid field 'occurrence'")
        if status == "external":
            owner = data.get("owner")
            if (
                not isinstance(owner, str)
                or owner == "local"
                or SLUG_RE.fullmatch(owner) is None
            ):
                issues.append(f"{where}: invalid field 'owner'")
        elif status == "historical-error":
            corrections = data.get("corrections")
            if (
                not isinstance(corrections, list)
                or not corrections
                or not all(
                    isinstance(value, str)
                    and DECISION_ID_RE.fullmatch(value)
                    for value in corrections
                )
            ):
                issues.append(f"{where}: invalid field 'corrections'")
            reason = data.get("reason")
            if not isinstance(reason, str) or not reason.strip():
                issues.append(f"{where}: invalid field 'reason'")
        else:
            issues.append(f"{where}: invalid field 'status'")
        return issues
    return [f"{where}: unknown metadata kind"]


def _scan_ledger_metadata(ledger: LedgerText) -> tuple[list[LedgerMeta], list[str]]:
    path, mask = ledger.path, ledger.fence_states
    found: list[LedgerMeta] = []
    issues: list[str] = []
    for index, line in enumerate(ledger.lines):
        if (
            mask[index] is not FenceState.OUTSIDE
            or not _has_ledger_meta_comment(line)
        ):
            continue
        where = f"{path}:{index + 1}"
        if not (line.startswith(LEDGER_META_PREFIX) and line.endswith(LEDGER_META_SUFFIX)):
            issues.append(f"{where}: malformed reserved ledger-meta marker")
            continue
        payload = line[len(LEDGER_META_PREFIX) : -len(LEDGER_META_SUFFIX)]
        try:
            data = json.loads(payload, object_pairs_hook=_metadata_object)
        except DuplicateLedgerMetadataKey:
            issues.append(f"{where}: duplicate ledger-meta JSON key")
            continue
        except _JSON_ERRORS:
            issues.append(f"{where}: malformed ledger-meta JSON")
            continue
        if not isinstance(data, dict):
            issues.append(f"{where}: ledger-meta payload must be an object")
            continue
        meta = LedgerMeta(index + 1, data)
        found.append(meta)
        issues.extend(_metadata_schema_issues(meta, path))
    return found, issues


def _receipt_effect_issues(ledger: LedgerText, metadata: list[LedgerMeta]) -> list[str]:
    path, text = ledger.path, ledger.text
    lines, fence_states = ledger.lines, ledger.fence_states
    issues: list[str] = []
    seen: dict[tuple[str, str], int] = {}
    finding_at_line: dict[int, str] = {}
    # One header scan per pass: rescanning per close/set-header receipt made a
    # pass O(receipts x lines) (f-20261105-01).
    header_matches: list[tuple[int, int, re.Match[str]]] | None = None
    headers_by_id: dict[str, list[tuple[int, re.Match[str]]]] | None = None

    def _headers() -> list[tuple[int, int, re.Match[str]]]:
        nonlocal header_matches
        if header_matches is None:
            header_matches = _unfenced_header_matches(text, fence_states)[1]
        return header_matches

    def _headers_for(finding_id: str) -> list[tuple[int, re.Match[str]]]:
        nonlocal headers_by_id
        if headers_by_id is None:
            headers_by_id = {}
            for _heading, index, match in _headers():
                headers_by_id.setdefault(match.group("id"), []).append((index, match))
        return headers_by_id.get(finding_id, [])

    if "**Area vocabulary:**" in text.split("### ", 1)[0]:
        for heading_index, header_index, match in _headers():
            end = _find_entry_span(lines, fence_states, header_index)
            for index in range(heading_index, end):
                finding_at_line[index + 1] = match.group("id")
    for meta in metadata:
        data = meta.data
        if (
            data.get("kind") != MUTATION_RECEIPT_KIND
            or _metadata_schema_issues(meta, path)
        ):
            continue
        command = str(data["command"])
        operation = str(data["operation"])
        duplicate = seen.get((command, operation))
        if duplicate is not None:
            issues.append(
                f"{path}:{meta.line}: duplicate mutation receipt identity; "
                f"first seen at line {duplicate}"
            )
        else:
            seen[(command, operation)] = meta.line
        count = cast(int, data["effect_lines"])
        start = meta.line - 1 - count
        if start < 0:
            issues.append(
                f"{path}:{meta.line}: mutation receipt effect_lines exceeds "
                "preceding content"
            )
            continue
        effect = lines[start : meta.line - 1]
        if _sha256_text("\n".join(effect)) != data["effect_sha256"]:
            issues.append(
                f"{path}:{meta.line}: mutation receipt effect_sha256 does not "
                "match its preceding effect block"
            )
            continue
        results = cast(list[str], data["results"])
        target = str(data["target"])
        if command in {"annotate", "close", "set-header"}:
            if results != [target] or ID_RE.fullmatch(target) is None:
                issues.append(
                    f"{path}:{meta.line}: {command} receipt has inconsistent "
                    "target/results"
                )
            effect_lines = range(start + 1, meta.line + 1)
            if any(finding_at_line.get(number) != target for number in effect_lines):
                issues.append(
                    f"{path}:{meta.line}: {command} receipt/effect is outside "
                    f"target finding {target}"
                )
            if command in {"close", "set-header"}:
                target_headers = _headers_for(target)
                if len(target_headers) != 1:
                    issues.append(
                        f"{path}:{meta.line}: {command} receipt target {target} has "
                        "no unique finding header"
                    )
                else:
                    header_index, header_match = target_headers[0]
                    if (
                        _sha256_text(lines[header_index]) != data.get("header_sha256")
                        or header_match.group("status") != data.get("header_status")
                    ):
                        issues.append(
                            f"{path}:{meta.line}: {command} receipt header effect does "
                            f"not match finding {target}"
                        )
        else:
            if target != "decisions-ledger" or not results:
                issues.append(
                    f"{path}:{meta.line}: record-decision receipt has "
                    "inconsistent target/results"
                )
            headings = [
                match.group("id")
                for _index, match in _decision_heading_matches(chr(10).join(effect))[1]
            ]
            if headings != results:
                issues.append(
                    f"{path}:{meta.line}: record-decision receipt results do "
                    "not match effect headings"
                )
    return issues


def _checked_header_value(header_field: str, value: str) -> str:
    """Validate a header field before embedding it into the ledger line."""
    if header_field == "Blocked":
        if value != "none" and SLUG_RE.match(value) is None:
            raise LedgerError(f"--blocked must be 'none' or a slug, not {value!r}")
    elif header_field == "Root":
        if value != "-" and SLUG_RE.match(value) is None:
            raise LedgerError(f"--root must be '-' or a slug, not {value!r}")
    elif header_field == "Status" and value not in STATUSES:
        raise LedgerError(f"--status must be one of {sorted(STATUSES)}, not {value!r}")
    elif header_field == "Entry" and value not in ENTRIES:
        raise LedgerError(f"--entry must be one of {sorted(ENTRIES)}, not {value!r}")
    return value


# ==== src/findings/reads.py: Ledger reads guarded against a rollback, and the pending ledger commit.

LEDGER_ROLLBACK_PREFIX = "ledger rollback refused:"
LEDGER_KEPT_CHANGING_CAUSE = "the committed ledger kept changing during the read"
LEDGER_READ_ATTEMPTS = 3
_LEDGER_ROLLBACK_CACHE: dict[tuple[str, str, str], tuple[list[str], int]] = {}
_LEDGER_BLOB_CACHE: dict[str, bytes] = {}


def _ledger_content(
    text: str, kind: str, *, strict: bool = True
) -> tuple[frozenset[str], frozenset[tuple[str, str]]]:
    """Extract the append-only identities using the ordinary ledger parsers."""
    ledger = LedgerText(Path(f"{kind}.md"), text)
    lines, mask = ledger.lines, ledger.fence_states
    metadata, issues = _scan_ledger_metadata(ledger)
    if kind == "findings":
        _lines, headings, orphans = _unfenced_header_matches(text, mask)
        if not load_vocabulary(lines, mask):
            issues.append("missing area vocabulary")
        if orphans:
            issues.append("orphaned finding headers")
        attached = {index for index, _, _ in headings}
        issues += [
            f"finding heading without a header: {line}"
            for index, (line, state) in enumerate(zip(lines, mask, strict=True))
            if state is FenceState.OUTSIDE and line.startswith("### ") and index not in attached
        ]
        ids = frozenset(match.group("id") for _, _, match in headings)
    elif kind == "decisions":
        _lines, headings = _decision_heading_matches(text, mask)
        ids = frozenset(match.group("id") for _, match in headings)
        issues += [
            f"malformed decision heading: {line}"
            for line, state in zip(lines, mask, strict=True)
            if state is FenceState.OUTSIDE and line.startswith("### d-")
            and DECISION_RE.match(line) is None
        ]
    else:
        raise ValueError("ledger kind must be findings or decisions")
    if strict and issues:
        raise LedgerError("could not parse ledger identities: " + ", ".join(issues))
    receipts = frozenset(
        (str(meta.data["command"]), str(meta.data["operation"]))
        for meta in metadata
        if meta.data.get("kind") == MUTATION_RECEIPT_KIND
        and isinstance(meta.data.get("command"), str)
        and isinstance(meta.data.get("operation"), str)
    )
    return ids, receipts


def _ledger_rollback(parent: str, candidate: str, kind: str) -> tuple[list[str], int]:
    """Return dropped entry IDs and the count of dropped receipt identities."""
    # Controller SQLite owns exports, and enrolment regenerates markdown into
    # one. The writer refuses to write or commit them, so this guard does not apply.
    if is_controller_export(parent) or is_controller_export(candidate):
        return [], 0
    try:
        parent_ids, parent_receipts = _ledger_content(parent, kind)
    except LedgerError as exc:
        raise LedgerError(f"HEAD does not validate ({exc})") from exc
    candidate_ids, candidate_receipts = _ledger_content(candidate, kind, strict=False)
    return sorted(parent_ids - candidate_ids), len(parent_receipts - candidate_receipts)


def _ledger_guard_refusal(cause: str) -> bool:
    return (
        cause.startswith(LEDGER_ROLLBACK_PREFIX)
        or LEDGER_KEPT_CHANGING_CAUSE in cause
    )


def _rollback_remedy(path: Path) -> str:
    return (
        "A concurrent commit's pre-commit stash may be holding the file. "
        "Retry once that commit has finished. If it persists, inspect "
        f"git diff HEAD -- {path}"
    )


def _ledger_parent_bytes(root: Path, blob: str) -> bytes:
    if blob not in _LEDGER_BLOB_CACHE:
        result = _git_for_ledger_bytes(root, "cat-file", "blob", blob)
        if result.returncode != 0:
            raise LedgerError(f"could not read committed ledger blob {blob}")
        _LEDGER_BLOB_CACHE[blob] = result.stdout
    return _LEDGER_BLOB_CACHE[blob]


def _refuse_ledger_rollback(
    root: Path, path: Path, blob: str | None, parent: str, candidate: bytes, kind: str
) -> None:
    if blob is None:
        return
    key = (blob, _sha256_bytes(candidate), kind)
    try:
        if key not in _LEDGER_ROLLBACK_CACHE:
            _LEDGER_ROLLBACK_CACHE[key] = _ledger_rollback(
                _ledger_parent_bytes(root, blob).decode("utf-8"), candidate.decode("utf-8"), kind
            )
        ids, receipts = _LEDGER_ROLLBACK_CACHE[key]
    except (LedgerError, UnicodeError) as exc:
        raise LedgerReadRefused(
            f"{LEDGER_ROLLBACK_PREFIX} {path}, parent {parent}: {exc}"
        ) from exc
    if ids or receipts:
        raise LedgerReadRefused(
            f"{LEDGER_ROLLBACK_PREFIX} {path}, parent {parent}: "
            f"dropped IDs {', '.join(ids) or '(none)'}, {receipts} receipt identities"
        )


def _head_ledger_blob(root: Path, relative: str) -> str | None:
    result = _git_for_ledger(root, "rev-parse", "--verify", "-q", "HEAD^{commit}")
    if result.returncode == 1 and not result.stdout.strip() and not result.stderr.strip():
        return None
    if result.returncode != 0:
        raise LedgerError(f"could not resolve HEAD: {_git_failure_detail(result)}")
    return _head_file_blob(root, result.stdout.strip(), relative)


def _read_working_ledger(ctx: CommandContext, path: Path, *, binary: bool) -> bytes | str:
    """Read a working ledger against a stable HEAD blob for persisting CLI calls."""
    def read() -> bytes | str:
        return path.read_bytes() if binary else path.read_text(encoding="utf-8")

    if not ctx.guarded_ledgers:
        return read()
    resolved = _resolved_repo_path(path)
    kind = ctx.guarded_ledgers.get(resolved)
    if kind is None:
        return read()
    root = ctx.workspace.root.resolve()
    if not resolved.is_relative_to(root):
        return read()
    relative = _repo_relative(resolved, root)
    try:
        for _ in range(LEDGER_READ_ATTEMPTS):
            before = _head_ledger_blob(root, relative)
            missing: FileNotFoundError | None = None
            try:
                candidate = read()
            except FileNotFoundError as exc:
                missing = exc
                candidate = b"" if binary else ""
            after = _head_ledger_blob(root, relative)
            if before != after:
                continue
            candidate_bytes = candidate if isinstance(candidate, bytes) else candidate.encode("utf-8")
            _refuse_ledger_rollback(root, path, before, f"HEAD blob {before}", candidate_bytes, kind)
            if missing is not None:
                raise missing
            return candidate
    except LedgerError as exc:
        if isinstance(exc, LedgerReadRefused):
            raise LedgerReadRefused(f"{exc}. {_rollback_remedy(path)}") from exc
        raise LedgerReadRefused(
            f"{LEDGER_ROLLBACK_PREFIX} {path}, parent HEAD blob: {exc}. {_rollback_remedy(path)}"
        ) from exc
    raise LedgerReadRefused(
        f"{path}: {LEDGER_KEPT_CHANGING_CAUSE}. Retry. "
        + _rollback_remedy(path)
    )


def _read_ledger_bytes(ctx: CommandContext, path: Path) -> bytes:
    return cast(bytes, _read_working_ledger(ctx, path, binary=True))


def _read_ledger_text(ctx: CommandContext, path: Path) -> str:
    return cast(str, _read_working_ledger(ctx, path, binary=False))


def _ledger_path_exists(ctx: CommandContext, path: Path) -> bool:
    if path.exists():
        return True
    if ctx.guarded_ledgers and _resolved_repo_path(path) in ctx.guarded_ledgers:
        with suppress(FileNotFoundError):
            _read_ledger_text(ctx, path)
    return False


def _note_ledger_replacement(ctx: CommandContext, path: Path, text: str) -> None:
    """Signal replacement immediately, before durability or cleanup can fail."""
    intent = ctx.intent
    if intent is not None and path == intent.ledger:
        intent.replaced = True
        intent.written_bytes = text.encode("utf-8")
        try:
            intent.head_at_write = _resolve_head(ctx.workspace.root.resolve())
        except (LedgerError, OSError, UnicodeError, RuntimeError):
            # An unborn repository has no commit to compare. The commit helper
            # will report its inability to commit later; recording no baseline
            # here keeps the replacement notification itself non-fatal.
            intent.head_at_write = None


def _register_ledger_commit(
    ctx: CommandContext,
    subject: str,
    identifiers: Collection[str],
    postcondition: Callable[..., bool],
) -> None:
    """Attach the subject and semantic HEAD check before ledger replacement.

    `LedgerCommitIntent.postcondition` says what the check is called with.
    """
    intent = ctx.intent
    if intent is None:
        return
    intent.subject = subject
    intent.identifiers = tuple(identifiers)
    intent.postcondition = postcondition


LEDGER_COMMIT_ENV = "FINDINGS_LEDGER_COMMIT"


# ==== src/findings/document.py: Parse and validate the findings and decisions ledgers and the Controller export.

class LedgerSnapshot(LedgerText):
    """One ledger at one moment, parsed at most once.

    ``path`` names the ledger in messages and locates the project manifest a Controller
    export needs. It is never read again, so a snapshot can hold text that is in no file.
    """

    @cached_property
    def parsed(self) -> tuple[list[Finding], list[str], frozenset[str]]:
        """The findings, the parse problems and the area vocabulary."""
        return _parse_findings(self)

    @cached_property
    def decisions(self) -> list[Decision]:
        return _parse_decisions(self)

    @cached_property
    def metadata_scan(self) -> tuple[list[LedgerMeta], list[str]]:
        """The well-formed metadata and the issues of the rest."""
        return _scan_ledger_metadata(self)


def _read_snapshot(ctx: CommandContext, path: Path) -> LedgerSnapshot:
    return LedgerSnapshot(path, _read_ledger_text(ctx, path))


def _read_optional_snapshot(ctx: CommandContext, path: Path) -> LedgerSnapshot:
    """Read a decisions ledger. An absent one is the same as an empty one."""
    text = _read_ledger_text(ctx, path) if _ledger_path_exists(ctx, path) else ""
    return LedgerSnapshot(path, text)


def load_vocabulary_from_project_manifest(manifest: Path) -> frozenset[str]:
    """Read the closed area set from ``.project.json`` for a Controller export.

    A Controller-generated ledger has no ``**Area vocabulary:**`` line; the
    project manifest is the authority for the closed set, the same rule the
    Controller's own filing path enforces. Still project data, never compiled in.
    """
    if not manifest.is_file():
        raise LedgerError(
            "Controller-generated ledger has no '**Area vocabulary:**' line and "
            f"{manifest} is missing — Controller exports read the closed area set "
            f"from {PROJECT_MANIFEST_NAME} findings.areas"
        )
    try:
        data = json.loads(manifest.read_text(encoding="utf-8"))
    except _JSON_ERRORS as exc:
        raise LedgerError(f"{manifest} is not valid JSON: {exc}") from exc
    findings_config = data.get("findings") if isinstance(data, dict) else None
    areas = (
        findings_config.get("areas") if isinstance(findings_config, dict) else None
    )
    if not isinstance(areas, dict) or not areas:
        raise LedgerError(
            f"{manifest} findings.areas is missing or empty — Controller exports "
            "read the closed area vocabulary from the project manifest"
        )
    vocabulary: set[str] = set()
    for values in areas.values():
        if not isinstance(values, list):
            raise LedgerError(
                f"{manifest} findings.areas values must be lists of area slugs"
            )
        for area in values:
            if not isinstance(area, str) or not area.strip():
                raise LedgerError(
                    f"{manifest} findings.areas contains a non-string or empty area"
                )
            vocabulary.add(area)
    return frozenset(vocabulary)


def _refuse_controller_export(path: Path, text: str, command: str) -> None:
    """Refuse a write to a ledger the Controller regenerates from SQLite.

    Every writer here appends or rewrites markdown entries. Against the fenced
    JSON form that write would either fail late or, worse, validate — a markdown
    tail is invisible to the JSON parser — and land outside the Controller's
    authoritative store, to be discarded at its next regeneration.
    """
    if is_controller_export(text):
        raise LedgerError(
            f"{path} is a Controller-generated export; {command} works only on "
            "the markdown ledger. The Controller owns this one: file and change "
            "findings through its findings tools instead"
        )


def _refuse_controller_export_at(path: Path, command: str) -> None:
    """``_refuse_controller_export`` for a writer that has not read the ledger yet.

    Reads only the bounded head the markers are honoured in, so the check costs
    nothing on a large ledger and leaves the writer's own full read, and its
    compare-and-swap baseline, as the first read of the text it writes. An
    unreadable ledger is left to that read, which already reports it in the
    command's vocabulary.
    """
    # Unguarded: this marker check persists nothing and must precede intake staging
    # by contract, while every later full ledger read is guarded.
    try:
        with path.open("rb") as handle:
            head = _controller_export_head(
                handle.read(CONTROLLER_EXPORT_HEAD_CHARS * 4)
            )
    except OSError:
        return
    _refuse_controller_export(path, head, command)


def _controller_export_payload(text: str) -> dict[str, object] | None:
    """Return the parsed JSON payload when ``text`` is a Controller export.

    A marker without a usable ``json`` fence is a hard error: falling through to
    the markdown parser would only fail later on the missing vocabulary line and
    hide the real defect.
    """
    if not is_controller_export(text):
        return None
    match = CONTROLLER_JSON_FENCE_RE.search(text)
    if match is None:
        raise LedgerError(
            "Controller-generated ledger is missing its fenced ```json payload"
        )
    try:
        payload = json.loads(match.group("body"))
    except _JSON_ERRORS as exc:
        raise LedgerError(f"Controller-generated ledger JSON is invalid: {exc}") from exc
    if not isinstance(payload, dict):
        raise LedgerError("Controller-generated ledger JSON must be an object")
    if not isinstance(payload.get("findings"), list):
        raise LedgerError("Controller-generated ledger JSON lacks a 'findings' array")
    return cast(dict[str, object], payload)


def _line_of_finding_id(text: str, finding_id: str) -> int:
    """Best-effort 1-based line of a finding id inside the export text."""
    match = re.search(rf'"id"\s*:\s*{re.escape(json.dumps(finding_id))}', text)
    if match is None:
        return 1
    return text.count("\n", 0, match.start()) + 1


def _optional_string_field(
    raw: dict[str, object], key: str, default: str, where: str
) -> str:
    """Map a nullable Controller string onto the markdown ``-``/``none`` default.

    Any non-empty string passes: a Controller blocker is an opaque wait key or
    prose, not a slug, and the slug rule for roots stays with ``validate``.
    """
    value = raw.get(key)
    if value is None:
        return default
    if isinstance(value, str) and value.strip():
        return value
    raise ValueError(f"{where}: {key} must be null or a non-empty string")


def _finding_from_controller(raw: object, index: int, text: str) -> Finding | str:
    """Map one Controller wire object to a Finding, or return a problem string.

    ``index`` is the object's position in the ``findings`` array, the only
    locator a problem has before an id is known.
    """
    if not isinstance(raw, dict):
        return f"Controller findings[{index}] is not an object"
    raw = cast(dict[str, object], raw)
    finding_id = raw.get("id")
    if not isinstance(finding_id, str) or not finding_id:
        return f"Controller findings[{index}] is missing a string id"
    line = _line_of_finding_id(text, finding_id)
    where = f"{finding_id} (line {line})"

    for key in ("status", "area", "entry", "title"):
        value = raw.get(key)
        if not isinstance(value, str) or not value:
            return f"{where}: missing string field '{key}'"
    try:
        blocked = _optional_string_field(raw, "blocked", BLOCKER_NONE, where)
        root = _optional_string_field(raw, "root", "-", where)
    except ValueError as exc:
        return str(exc)

    body_lines: list[str] = []
    body_text = raw.get("body")
    if isinstance(body_text, str) and body_text.strip():
        body_lines.append(body_text)

    files = raw.get("files")
    if files is None:
        files = []
    elif not isinstance(files, list):
        return f"{where}: files must be an array"
    for path in files:
        if not isinstance(path, str) or not path.strip():
            return f"{where}: files entries must be non-empty strings"
        # Feed paths() / related the same backtick form the markdown ledger uses.
        body_lines.append(f"* **Where:** `{path}`.")

    brief = raw.get("decision_brief")
    if isinstance(brief, dict):
        for label, key in (
            ("Decision", "question"),
            ("Recommend", "recommend"),
            ("Session", "session_id"),
        ):
            value = brief.get(key)
            if isinstance(value, str) and value.strip():
                body_lines.append(f"* **{label}:** {value}")

    status = cast(str, raw["status"])
    if status == "rejected" and not any(REJECTED_RE.search(item) for item in body_lines):
        triage = raw.get("triage")
        evidence = triage.get("evidence") if isinstance(triage, dict) else None
        if isinstance(evidence, str) and evidence.strip():
            reason = evidence
        elif isinstance(body_text, str) and body_text.strip():
            reason = body_text
        else:
            reason = "Controller triage rejected this finding"
        body_lines.append(f"* **Why rejected:** {reason}")

    if not body_lines:
        return f"{where}: entry has no body and no files"

    return Finding(
        id=finding_id,
        status=status,
        area=cast(str, raw["area"]),
        root=root,
        entry=cast(str, raw["entry"]),
        blocked=blocked,
        title=cast(str, raw["title"]),
        section=CONTROLLER_EXPORT_SECTION,
        line=line,
        body=body_lines,
        body_fenced=[False] * len(body_lines),
        source_sha256=_sha256_text(
            json.dumps(raw, sort_keys=True, separators=(",", ":"), ensure_ascii=False)
        ),
    )


def parse_controller_export(
    payload: dict[str, object], text: str, manifest: Path
) -> tuple[list[Finding], list[str], frozenset[str]]:
    """Parse a Controller-generated JSON ledger export."""
    vocabulary = load_vocabulary_from_project_manifest(manifest)
    findings: list[Finding] = []
    problems: list[str] = []
    for index, raw in enumerate(cast(list[object], payload["findings"])):
        mapped = _finding_from_controller(raw, index, text)
        if isinstance(mapped, str):
            problems.append(mapped)
        else:
            findings.append(mapped)
    return findings, problems, vocabulary


def _body_line_kind(line: str, fence_state: FenceState) -> bool | None:
    """Return whether one parser line is body text and if it is fenced."""
    if fence_state is FenceState.CONTENT:
        return True if line.strip() else None
    if fence_state is FenceState.DELIMITER:
        return None
    if line.strip() and not HRULE_RE.fullmatch(line):
        return False
    return None


def _path_snapshot(path: Path) -> LedgerSnapshot:
    """Read a ledger for an in-process caller, which runs no command and has no context."""
    return LedgerSnapshot(path, path.read_text(encoding="utf-8"))


def parse(
    path: Path, *, text: str | None = None
) -> tuple[list[Finding], list[str], frozenset[str]]:
    """Parse the ledger at ``path``, or ``text`` in its place.

    Without ``text`` this is for in-process callers. A command reads through its context.
    """
    return (_path_snapshot(path) if text is None else LedgerSnapshot(path, text)).parsed


def _parse_findings(
    ledger: LedgerSnapshot,
) -> tuple[list[Finding], list[str], frozenset[str]]:
    text = ledger.text
    controller = _controller_export_payload(text)
    if controller is not None:
        # The manifest sits beside ``tasks/``.
        return parse_controller_export(
            controller, text, ledger.path.parent.parent / PROJECT_MANIFEST_NAME
        )
    lines, fence_states = ledger.lines, ledger.fence_states
    vocabulary = load_vocabulary(lines, fence_states)

    findings: list[Finding] = []
    problems: list[str] = []
    _, header_matches, orphans = _unfenced_header_matches(text, fence_states)
    headers_by_heading = {
        heading_index: (header_index, match)
        for heading_index, header_index, match in header_matches
    }
    problems.extend(
        f"line {idx + 1}: orphaned header line was not attached to an eligible '### ' "
        "heading by the parser's forward lookahead"
        for idx, _match in orphans
    )
    section = "(none)"
    pending: Finding | None = None
    # 1-based line of the header already consumed by the lookahead below, so the
    # main loop does not re-encounter it and report it as a duplicate.
    consumed_header_line = -1

    for idx, line in enumerate(lines, start=1):
        fence_state = fence_states[idx - 1]
        if fence_state is not FenceState.OUTSIDE:
            body_kind = _body_line_kind(line, fence_state)
            if pending is not None and body_kind is not None:
                pending.body.append(line)
                pending.body_fenced.append(body_kind)
            continue
        if line.startswith("# "):
            pending = None
            continue
        if line.startswith("## "):
            pending = None
            section = line[3:].strip()
            continue
        if line.startswith("### "):
            title = line[4:].strip()
            header_info = headers_by_heading.get(idx - 1)
            if header_info is None:
                problems.append(
                    f"line {idx}: '{title}' has no valid header line as its first bullet"
                )
                pending = None
                continue
            header_index, match = header_info
            consumed_header_line = header_index + 1
            pending = Finding(
                id=match.group("id"),
                status=match.group("status"),
                area=match.group("area"),
                root=match.group("root"),
                entry=match.group("entry"),
                blocked=match.group("blocked"),
                title=title,
                section=section,
                line=idx,
            )
            findings.append(pending)
            continue
        if pending is None:
            continue
        if idx == consumed_header_line:
            continue
        governed_by = GOVERNED_BY_RE.fullmatch(line)
        if governed_by is not None:
            if pending.governed_by:
                problems.append(
                    f"{pending.id} (line {idx}): a second '**Governed-by:**' "
                    "bullet in one entry — the contract allows exactly one"
                )
            else:
                pending.governed_by.update(
                    match.group("id")
                    for match in QUALIFIED_DECISION_RE.finditer(
                        governed_by.group("ids")
                    )
                    if match.group("owner") in {None, "local"}
                )
        if HEADER_MARKER in line and line.startswith("* "):
            # The first header was consumed above; any further one is a second
            # header in the same entry, which the contract forbids.
            problems.append(
                f"{pending.id} (line {idx}): a second header line in one entry — "
                "the contract allows exactly one"
            )
            continue
        body_kind = _body_line_kind(line, fence_state)
        if body_kind is not None:
            pending.body.append(line)
            pending.body_fenced.append(body_kind)

    return findings, problems, vocabulary


def validate(
    findings: list[Finding],
    problems: list[str],
    vocabulary: frozenset[str],
    *,
    allow_pending: bool = False,
) -> list[str]:
    issues = list(problems)
    seen: dict[str, Finding] = {}

    for f in findings:
        where = f"{f.id} (line {f.line})"
        blocker_class = classify_blocker(f.blocked)
        id_match = ID_RE.match(f.id)
        if f.id == PENDING_ID and allow_pending:
            id_match = None
        elif not id_match:
            issues.append(f"{where}: id must be f-YYYYMMDD-nn")
        else:
            try:
                datetime.strptime(id_match.group(1), "%Y%m%d").astimezone()
            except ValueError:
                issues.append(
                    f"{where}: id carries an impossible date '{id_match.group(1)}'"
                )
        if f.id in seen:
            issues.append(
                f"{where}: duplicate id, first seen at line {seen[f.id].line}"
            )
        seen[f.id] = f
        if f.status not in STATUSES:
            issues.append(f"{where}: status '{f.status}' not in {sorted(STATUSES)}")
        if f.area not in vocabulary:
            issues.append(
                f"{where}: area '{f.area}' is not in the ledger's area vocabulary "
                f"{sorted(vocabulary)} — add it there deliberately or use an existing one"
            )
        if f.root != "-" and not SLUG_RE.match(f.root):
            issues.append(f"{where}: root '{f.root}' must be a slug or '-'")
        if f.entry not in ENTRIES:
            issues.append(f"{where}: entry '{f.entry}' not in {sorted(ENTRIES)}")
        if (
            blocker_class != BLOCKER_NONE
            and not f.controller_export
            and not SLUG_RE.match(f.blocked)
        ):
            issues.append(f"{where}: blocked '{f.blocked}' must be a slug or 'none'")
        if not f.body:
            issues.append(f"{where}: entry has a header but no body")

        for index, line in enumerate(f.body):
            is_fenced = index < len(f.body_fenced) and f.body_fenced[index]
            if is_fenced or not GOVERNED_BY_MARKER_RE.match(line):
                continue
            if GOVERNED_BY_RE.fullmatch(line) is None:
                issues.append(
                    f"{where}: '**Governed-by:**' must be a top-level '* ' bullet "
                    "listing one or more d-YYYYMMDD-nn, local:d-YYYYMMDD-nn, or "
                    "repo-slug:d-YYYYMMDD-nn decision references, comma-separated"
                )

        joined = _unfenced_body(f)
        if f.status == "rejected" and not REJECTED_RE.search(joined):
            issues.append(
                f"{where}: status 'rejected' needs a '**Why rejected:**' bullet with a "
                "stated reason why this is genuinely not a defect"
            )
        if f.status == "open" and f.blocked in ANSWERABLE_BLOCKERS:
            issues.extend(_park_brief_issues(where, joined, f.blocked))

    return issues


def _impact_class_issues(findings: list[Finding]) -> list[str]:
    """Validate the new body field without changing the imported legacy validator."""
    if not _impact_queue_enabled():
        return []
    issues = []
    for finding in findings:
        value, explicit = finding.impact_class()
        if explicit and value not in IMPACT_CLASSES:
            issues.append(
                f"{finding.id} (line {finding.line}): '**Impact class:**' value "
                f"{value!r} is not in {sorted(IMPACT_CLASSES)}"
            )
    return issues


def _impact_admission_issues(finding: Finding, where: object) -> list[str]:
    """Apply the out-of-diff scenario bar on every new-entry admission route."""
    if not _impact_queue_enabled():
        return []
    body = _unfenced_body(finding)
    if OUTSIDE_DIFF_RE.search(body) and not FAILURE_SCENARIO_RE.search(body):
        return [
            f"{where}: '**Spotted outside diff:**' needs a non-empty "
            "'**Failure scenario:**' bullet naming input or user action → wrong result. "
            "Run `findings.py related --file <path>`, then "
            "`findings.py annotate <nearest-id> <note-file>`. "
            "The bar is the scenario, never size or effort."
        ]
    return []


def _repeated_field_issues(finding: Finding, where: object) -> list[str]:
    """Refuse repeated single-valued top-level fields on pending entry admission."""
    if not _strict_reporting_enabled():
        return []
    counts: dict[str, int] = {}
    for match in TOP_LEVEL_FIELD_RE.finditer(_unfenced_body(finding)):
        name = match.group("name")
        counts[name] = counts.get(name, 0) + 1
    return [
        f"{where}: field '**{name}:**' appears {count} times; "
        "an entry carries each field once — merge the bullets"
        for name, count in sorted(counts.items())
        if count > 1 and name not in REPEATABLE_ENTRY_FIELDS
    ]


def _park_brief_issues(where: str, joined: str, slug: str = HUMAN_DECISION) -> list[str]:
    """Check a `human-decision` park's brief, reporting every missing part.

    Two properties that were both wrong until 2026-09-01:

    * **All missing markers are reported at once.** These were an ``elif``
      chain, so a brief missing three of them surfaced one per attempt. That is
      merely annoying for ``check``, but every locked ledger mutation validates
      the whole file first, so each undisclosed omission kept refusing every
      write to the ledger until someone guessed the next one.
    * **The markers are searched inside the brief, not the whole entry.** The
      contract places the brief last, running from ``**Decision:**`` to the end
      of the entry. Searching the whole body let an unrelated or historical
      ``**Product impact:**`` bullet somewhere above the question satisfy the
      gate for a question that never had one -- which is exactly the bypass the
      gate exists to close.
    """
    decision = DECISION_BRIEF_RE.search(joined)
    if decision is None:
        return [
            f"{where}: blocked on {slug} but carries no "
            "'**Decision:**' bullet — state the question, the options and what "
            "each costs, while the investigation that produced them is loaded"
        ]

    brief = joined[decision.start() :]
    issues: list[str] = []
    if not RECOMMEND_RE.search(brief):
        issues.append(
            f"{where}: has a '**Decision:**' bullet but no '**Recommend:**' in "
            "the brief — park with a recommendation so answering is a "
            "confirmation, not an investigation"
        )
    if not SESSION_RE.search(brief):
        issues.append(
            f"{where}: has a '**Decision:**' brief but no '**Session:**' id — "
            "name the parking session so its transcript can be mined instead "
            "of the investigation being re-derived"
        )
    impact = PRODUCT_IMPACT_RE.search(brief)
    if impact is None:
        issues.append(
            f"{where}: has a '**Decision:**' brief but no "
            "'**Product impact:**' — state what a user of the app sees, gets, "
            "pays or is promised differently depending on the answer. If that "
            "sentence cannot be written, the question is technical and does "
            "not park: decide it, record it in tasks/decisions.md, and name "
            "the decision in the completion message"
        )
    elif VACUOUS_IMPACT_RE.match(impact.group("impact").strip()):
        issues.append(
            f"{where}: its '**Product impact:**' says there is none "
            f"({impact.group('impact').strip()!r}), which is the answer that "
            "disqualifies the park rather than satisfying it. A question with "
            "no product impact is technical: clear the blocker and decide it, "
            "or give it a slug naming the precondition it actually waits on"
        )
    return issues


def _path_decisions(path: Path) -> LedgerSnapshot:
    return _path_snapshot(path) if path.exists() else LedgerSnapshot(path, "")


# Consumer tests call `load_decisions`, `malformed_decision_headings` and
# `malformed_superseded_trailers` with a path. In here, share one snapshot instead.
def load_decisions(path: Path) -> list[Decision]:
    """Parse the sibling decisions ledger. Absent or empty is fine."""
    return _path_decisions(path).decisions


def malformed_decision_headings(path: Path) -> list[str]:
    return _decision_heading_issues(_path_decisions(path))


def malformed_superseded_trailers(path: Path) -> list[str]:
    return _superseded_trailer_issues(_path_decisions(path))


def _parse_decisions(ledger: LedgerSnapshot) -> list[Decision]:
    decisions: list[Decision] = []
    pending: Decision | None = None
    mask = ledger.fence_states
    for number, line in enumerate(ledger.lines, 1):
        # The mask governs the WHOLE line, not just whether its paths count. Until
        # 2026-08-22 it gated only the body, so a fenced example heading still became a
        # real decision and a fenced `Governs:` still created a binding link -- the
        # ledger documents its own entry shape in exactly such a fence.
        if mask[number - 1] is not FenceState.OUTSIDE:
            if pending is not None:
                pending.body.append(line)
                pending.body_fenced.append(True)
            continue
        match = DECISION_RE.match(line)
        if match:
            pending = Decision(
                match.group("id"),
                match.group("question").strip(),
                set(),
                line=number,
            )
            decisions.append(pending)
            continue
        if pending is None:
            continue
        pending.body.append(line)
        pending.body_fenced.append(False)
        governs = GOVERNS_RE.search(line)
        if governs:
            pending.governs.update(
                match.group("id")
                for match in QUALIFIED_FINDING_RE.finditer(governs.group("ids"))
                if match.group("owner") in {None, "local"}
            )
        superseded_by = SUPERSEDED_BY_RE.search(_mask_inline_code_spans(line))
        if superseded_by:
            refs = superseded_by.group("refs").replace("`", "")
            pending.superseded_by = "" if refs == "-" else refs
    return decisions


def _duplicate_decision_issues(ledger: LedgerSnapshot) -> list[str]:
    """Report any id carried by two different decision headings.

    A decision id is the stable reference everything else cites — findings carry
    it in ``Governed-by:``, plans and commit messages name it. A duplicate makes
    every one of those citations unresolvable without reading both entries and
    guessing from context, which is exactly how `f-20260820-09` was found: a plan
    cited `d-20260819-20` and the reviewing lenses could not tell which decision
    was meant.

    **Fatal, not a warning.** A duplicate is born the moment a run appends a
    decision without looking at what the last one took, and at that moment it is
    free to fix — nothing cites the new entry yet. One citation later, renumbering
    trades the duplicate for a dangling reference. So this has to bite at creation
    time, which is `check` running after every cluster.
    """
    seen: dict[str, int] = {}
    issues: list[str] = []
    for decision in ledger.decisions:
        first = seen.get(decision.id)
        if first is None:
            seen[decision.id] = decision.line
            continue
        issues.append(
            f"{ledger.path}:{decision.line}: decision id {decision.id} is "
            f"already used at line {first}. Keep it on the entry with live "
            f"inbound references and give this one the next free id for its date."
        )
    return issues


def _decision_heading_issues(ledger: LedgerSnapshot) -> list[str]:
    """Report a heading that tries to be a decision and misses the strict form.

    `DECISION_RE` is exact, so a heading written with a plain hyphen or at the
    wrong level is not a malformed decision to the parser — it is not a decision
    at all. It then carries an id nothing can see, which is precisely what
    `_duplicate_decision_issues` above has to see to do its job: the escaped entry can
    reuse a live id and `check` stays green. Reported separately from the
    duplicates so the message names the real problem rather than its consequence.
    """
    issues: list[str] = []
    mask = ledger.fence_states
    for number, line in enumerate(ledger.lines, 1):
        if mask[number - 1] is not FenceState.OUTSIDE:
            continue
        if DECISION_MARKER_RE.match(line) and not DECISION_RE.match(line):
            issues.append(
                f"{ledger.path}:{number}: malformed decision heading. Expected "
                "'### d-YYYYMMDD-nn — <the question, as a question>'."
            )
    return issues


def _superseded_trailer_issues(ledger: LedgerSnapshot) -> list[str]:
    """Report a supersession trailer whose reference list or sentinel is malformed.

    The decisions ledger documents its own format in fenced examples, so the same
    mask as ``_parse_decisions`` and ``_decision_heading_issues`` must govern this
    validation scan too. A malformed trailer is an explicit authoring error, not an
    absent supersession link that the queue should silently ignore.
    """
    mask = ledger.fence_states
    issues: list[str] = []
    for number, line in enumerate(ledger.lines, 1):
        if mask[number - 1] is not FenceState.OUTSIDE:
            continue
        masked_line = _mask_inline_code_spans(line)
        if any(
            SUPERSEDED_BY_RE.match(masked_line, marker.start()) is None
            for marker in SUPERSEDED_BY_MARKER_RE.finditer(masked_line)
        ):
            issues.append(
                f"{ledger.path}:{number}: malformed Superseded-by trailer. "
                "Expected '**Superseded-by:** d-YYYYMMDD-nn', "
                "'**Superseded-by:** local:d-YYYYMMDD-nn', "
                "'**Superseded-by:** repo-slug:d-YYYYMMDD-nn', or "
                "'**Superseded-by:** -'; references may be comma-separated, "
                "optionally backtick-quoted and "
                "followed by punctuation."
            )
    return issues


def _decision_structure_issues(ledger: LedgerSnapshot) -> list[str]:
    """Every structural problem of a decisions ledger, before its citations."""
    return (
        _decision_heading_issues(ledger)
        + _superseded_trailer_issues(ledger)
        + _duplicate_decision_issues(ledger)
    )


def _metadata_issues(ledger: LedgerSnapshot) -> list[str]:
    """Malformed metadata, and receipts that do not match the effect they record."""
    metadata, issues = ledger.metadata_scan
    return issues + _receipt_effect_issues(ledger, metadata)


def _decision_clause_one_issues(entry: str) -> list[str]:
    """Report clause-1 fields missing from decisions in one recording input."""
    lines, headings = _decision_heading_matches(entry, include_pending=True)
    fence_states = _fence_mask(lines)
    issues: list[str] = []
    for position, (heading_index, match) in enumerate(headings):
        end = headings[position + 1][0] if position + 1 < len(headings) else len(lines)
        body = chr(10).join(
            line
            for index, line in enumerate(
                lines[heading_index + 1 : end], heading_index + 1
            )
            if fence_states[index] is FenceState.OUTSIDE
        )
        missing = [
            field
            for field in DECISION_CLAUSE_ONE_FIELDS
            if DECISION_FIELD_RE[field].search(body) is None
        ]
        if missing:
            issues.append(
                f"### {match.group('id')} — {match.group('question')} is missing "
                "clause 1 field(s): " + ", ".join(missing)
            )
        # The trailer is not decoration. `set-trailer` can ADD one to an entry
        # that predates the requirement, but that is a repair for history, not a
        # licence to keep writing entries without it: the added bullet records
        # the supersession without recording who decided the entry, because that
        # is no longer recoverable at supersession time. A new record can carry
        # both, so it must. `check` does not read the trailer either, so the
        # writer is the only place this can be caught. Measured 2026-09-09:
        # d-20260909-05 and -06 were recorded without it and passed every gate.
        if SUPERSEDED_BY_RE.search(body) is None:
            issues.append(
                f"### {match.group('id')} — {match.group('question')} is missing "
                "the `* **Decided by:** <session/run> · **Superseded-by:** -` "
                "trailer; `set-trailer` would have to repair this entry later, "
                "and by then the decider is unrecoverable"
            )
        if GOVERNS_RE.search(body) is None:
            issues.append(
                f"### {match.group('id')} — {match.group('question')} is missing "
                "the `* **Governs:**` bullet; write the finding ids it governs, "
                "or `-`"
            )
    return issues


# ==== src/findings/files.py: Atomic file publication, filing receipts, the publish lock and scratch files.

LEDGER_LOCK_RETRY_INTERVAL_SECONDS = 0.05

# `_unique_suffix` cannot repeat within a process, so a second attempt is not this
# process colliding with itself. It recovers from a name another process already
# took, or from a filesystem that refused the link. Bounded rather than `while
# True` so a persistent collision errors out instead of hanging in a filing session.
PUBLISH_NAME_ATTEMPTS = 8
# A publisher must never wait forever behind a crashed or wedged writer. The
# lock is a short fence around rename/link and claim cleanup, so callers report a
# retryable refusal when this bounded window expires.
PUBLISH_LOCK_TIMEOUT_SECONDS = 30.0
RECEIPT_DIGEST_HEX_LENGTH = 64
# A completed `.part` is adopted only after this grace period. A live publisher
# keeps the publish lock, so the grace protects only writers from older versions
# that did not use that fence.
ORPHAN_PART_GRACE_SECONDS = 60.0
# Scratch files are intentionally retained for a while because one candidate
# writer remains outside the ledger lock. The bound is explicit: a writer paused
# for an hour is outside the supported write window, and a swept candidate makes
# the failed write visible rather than silently losing it.
SCRATCH_GRACE_SECONDS = 3600.0

# An older vendored writer still leaves `.candidate-` files behind when it is killed.
_GENERATED_SCRATCH_RE = re.compile(r"^(?P<target>.+)\.(?:tmp|candidate)-\d+-\d+-\d+$")

# Guarantees the suffix below differs on every call within this process. The
# clock cannot: `time.time_ns()` is wall-clock, so it can repeat on a coarse
# source and step backwards under NTP. That is not merely untidy -- the spool
# publisher retries on a name collision, so a clock that repeats would spin.
_SUFFIX_SEQUENCE = itertools.count()


def _publish_stamp() -> str:
    """The `YYYYMMDD-HHMMSS` half of a published spool name.

    Split out from `cmd_file` so a test can freeze it. The published name is
    `<stamp>-<suffix>`, and pinning only the suffix leaves the STAMP free: two
    filings a second apart then get different names and no collision, so a test
    written to prove that a taken name is refused quietly proves nothing instead.
    That is not hypothetical -- it passed for months and first went red inside a
    271-second full-gate run, where the two filings straddled a second boundary.
    """
    return f"{datetime.now().astimezone():%Y%m%d-%H%M%S}"


def _unique_suffix() -> str:
    """A per-process, per-call token for a filename that must not collide.

    PID separates processes, the counter separates calls within one, and the
    timestamp is there to keep the name readable and roughly ordered rather than
    to carry uniqueness. Every filename that must not collide is built from this,
    so the rule lives here once rather than in four places.
    """
    return f"{os.getpid()}-{time.time_ns()}-{next(_SUFFIX_SEQUENCE)}"


def _fsync_directory(directory: Path) -> None:
    """Make directory entries in ``directory`` durable."""
    directory_fd = os.open(directory, os.O_RDONLY | os.O_DIRECTORY)
    synced = False
    try:
        os.fsync(directory_fd)
        synced = True
    finally:
        try:
            os.close(directory_fd)
        except OSError as exc:
            # Never re-raise here. A ``raise`` inside ``finally`` replaces the
            # fsync exception already in flight, so report the cleanup failure
            # and let the durability error propagate.
            detail = (
                "after directory fsync" if synced else "after a failed directory fsync"
            )
            print(
                f"WARN could not clean up directory file descriptor {directory_fd} "
                f"{detail}: {exc}",
                file=sys.stderr,
            )


def _atomic_write(
    path: Path,
    text: str,
    *,
    durable_directory: bool = False,
    on_replace: Callable[[], None] | None = None,
) -> None:
    """Replace ``path`` atomically and apply the requested durability policy.

    The temp-file fsync is always fatal: no write is committed until it succeeds.
    The containing-directory fsync is fatal only for replayable writes whose
    surviving receipt or intent would otherwise make a false promise. Ordinary
    ledger mutations warn after ``os.replace`` because their retry is a blind
    append and the mutation is already visible.

    ``on_replace`` runs right after the replacement, before durability or cleanup can fail.
    """
    tmp = path.with_name(f"{path.name}.tmp-{_unique_suffix()}")
    committed = False
    try:
        with tmp.open("w", encoding="utf-8") as handle:
            handle.write(text)
            handle.flush()
            os.fsync(handle.fileno())
        os.replace(tmp, path)
        if on_replace is not None:
            on_replace()
        committed = True
        try:
            _fsync_directory(path.parent)
        except OSError as exc:
            if durable_directory:
                raise
            print(
                f"WARN could not durably sync directory {path.parent} after "
                f"replacing {path}: {exc}",
                file=sys.stderr,
            )
    finally:
        try:
            tmp.unlink(missing_ok=True)
        except OSError as exc:
            # Never re-raise here. A ``raise`` inside ``finally`` replaces the
            # exception already in flight, so a failed write followed by a failed
            # cleanup would reach ``main`` as "could not remove /tmp/...tmp-x" and
            # the reason the ledger could not be written would be gone. For a tool
            # whose whole purpose is not losing findings, that is the wrong half to
            # keep. Report the orphaned temporary file instead, so both diagnostics
            # survive, and let the primary error propagate.
            detail = (
                "after atomic write" if committed else "after a failed atomic write"
            )
            print(
                f"WARN could not clean up temporary file {tmp} {detail}: {exc}",
                file=sys.stderr,
            )


def publish_lock_path(spool: Path) -> Path:
    """Return the persistent publish fence beside ``spool``."""
    return spool.with_name(f"{spool.name}.publish.lock")


def receipt_directory(inbox: Path) -> Path:
    """Return the durable filing-receipt directory beside ``inbox``."""
    return inbox.with_name(f"{inbox.name}.receipts")


def _receipt_path(inbox: Path, entry: str, *, filing_token: str | None = None) -> Path:
    digest = hashlib.sha256(entry.encode("utf-8")).hexdigest()
    suffix = f"-{filing_token}" if filing_token is not None else ""
    return receipt_directory(inbox) / f"{digest}{suffix}.json"


def _write_receipt(path: Path, record: dict[str, str]) -> None:
    """Atomically persist a receipt and its directory entry to stable storage."""
    try:
        receipt_directory_existed = path.parent.exists()
        path.parent.mkdir(parents=True, exist_ok=True)
        if not receipt_directory_existed:
            _fsync_directory(path.parent.parent)
        serialized = json.dumps(record, sort_keys=True, separators=(",", ":")) + "\n"
        _atomic_write(path, serialized, durable_directory=True)
    except LedgerError:
        raise
    except OSError as exc:
        raise LedgerError(f"could not write filing receipt {path}: {exc}") from exc


def _published_receipt_record(
    published: str, receipt: dict[str, str] | None = None
) -> dict[str, str]:
    """Build a published receipt while preserving its part identity."""
    record = {"state": "published", "published": published}
    if receipt is not None and "part" in receipt:
        record["part"] = receipt["part"]
    return record


def _read_receipt(path: Path) -> dict[str, str] | None:
    """Read one receipt, refusing every shape whose recovery is ambiguous."""
    try:
        raw = path.read_text(encoding="utf-8")
    except FileNotFoundError as exc:
        if _entry_state(path) != _ENTRY_BROKEN:
            return None
        raise LedgerError(f"could not read filing receipt {path}: {exc}") from exc
    except (OSError, UnicodeError) as exc:
        raise LedgerError(f"could not read filing receipt {path}: {exc}") from exc
    try:
        record = json.loads(raw)
    except _JSON_ERRORS as exc:
        raise LedgerError(f"could not read filing receipt {path}: {exc}") from exc
    if not isinstance(record, dict):
        raise LedgerError(f"malformed filing receipt {path}: expected a JSON object")
    state = record.get("state")
    published = record.get("published")
    if state not in {"publishing", "published", "merged", "quarantined"}:
        raise LedgerError(f"malformed filing receipt {path}: invalid state {state!r}")
    if (
        not isinstance(published, str)
        or not published
        or Path(published).name != published
    ):
        raise LedgerError(
            f"malformed filing receipt {path}: invalid published filename"
        )
    identifier = record.get("id")
    part = record.get("part")
    reason = record.get("reason")
    refused = record.get("refused")
    if part is not None and (
        not isinstance(part, str) or not part or Path(part).name != part
    ):
        raise LedgerError(f"malformed filing receipt {path}: invalid part filename")
    if state == "merged":
        if not isinstance(identifier, str) or ID_RE.fullmatch(identifier) is None:
            raise LedgerError(f"malformed filing receipt {path}: invalid merged id")
    elif state == "quarantined":
        if (
            not isinstance(reason, str)
            or not reason
            or not isinstance(refused, str)
            or not refused
            or (
                identifier is not None
                and (
                    not isinstance(identifier, str)
                    or ID_RE.fullmatch(identifier) is None
                )
            )
        ):
            raise LedgerError(
                f"malformed filing receipt {path}: invalid quarantine record"
            )
    elif identifier is not None and (
        not isinstance(identifier, str) or ID_RE.fullmatch(identifier) is None
    ):
        raise LedgerError(f"malformed filing receipt {path}: invalid recorded id")
    return {
        key: value
        for key, value in record.items()
        if key in {"state", "published", "id", "part", "reason", "refused"}
        and isinstance(value, str)
    }


@dataclass
class ReceiptIndex:
    """Relevant receipts indexed once for one publish-locked merge."""

    by_name: dict[str, tuple[Path, dict[str, str]]] = field(default_factory=dict)
    by_filing: dict[tuple[str, str], list[tuple[Path, dict[str, str]]]] = field(
        default_factory=dict
    )
    by_part: dict[str, tuple[Path, dict[str, str]]] = field(default_factory=dict)


def _receipt_index(inbox: Path, digests: set[str]) -> ReceiptIndex:
    """Index only receipts relevant to this batch with one directory scan."""
    index = ReceiptIndex()
    directory = receipt_directory(inbox)
    try:
        entries = os.scandir(directory)
    except FileNotFoundError as exc:
        if _entry_state(directory) != _ENTRY_BROKEN:
            return index
        raise LedgerError(
            f"could not enumerate filing receipts {directory}: {exc}"
        ) from exc
    except OSError as exc:
        raise LedgerError(
            f"could not enumerate filing receipts {directory}: {exc}"
        ) from exc
    with entries:
        for entry in entries:
            digest = entry.name[:RECEIPT_DIGEST_HEX_LENGTH]
            if digest not in digests or not entry.name.endswith(".json"):
                continue
            path = Path(entry.path)
            record = _read_receipt(path)
            if record is None:
                continue
            index.by_name[path.name] = (path, record)
            index.by_filing.setdefault((digest, record["published"]), []).append(
                (path, record)
            )
            part = record.get("part")
            if part is not None:
                existing = index.by_part.get(part)
                if existing is not None and existing[0] != path:
                    raise LedgerError(
                        f"filing receipts {existing[0]} and {path} both name part {part}"
                    )
                index.by_part[part] = (path, record)
    return index


def _record_publishing(
    receipt_path: Path, receipt: dict[str, str] | None, candidate: Path
) -> None:
    """Persist one publishing-name transition while preserving its part."""
    if receipt is None or receipt["state"] != "publishing":
        return
    receipt["published"] = candidate.name
    record = {"state": "publishing", "published": candidate.name}
    if "part" in receipt:
        record["part"] = receipt["part"]
    _write_receipt(receipt_path, record)


def _link_with_retries(
    part: Path,
    candidate_for: Callable[[int], Path],
    before_link: Callable[[Path], None] | None = None,
) -> Path:
    """Link ``part`` under a collision-safe candidate name."""
    for attempt in range(PUBLISH_NAME_ATTEMPTS):
        candidate = candidate_for(attempt)
        if before_link is not None:
            before_link(candidate)
        try:
            os.link(part, candidate)
        except FileExistsError:
            continue
        return candidate
    raise LedgerError(
        f"could not find a free name in {part.parent} after "
        f"{PUBLISH_NAME_ATTEMPTS} attempts; the entry was NOT filed"
    )


@contextmanager
def _publish_lock(
    lock: Path, wait_window_seconds: float | None = None
) -> Iterator[None]:
    """Hold a bounded exclusive fence for one spool's publish window."""
    if wait_window_seconds is None:
        wait_window_seconds = PUBLISH_LOCK_TIMEOUT_SECONDS
    try:
        fd = os.open(lock, os.O_CREAT | os.O_RDWR | os.O_NOFOLLOW, 0o644)
    except OSError as exc:
        raise LedgerError(f"could not open publish lock {lock}: {exc}") from exc
    try:
        started = time.monotonic()
        deadline = started + wait_window_seconds
        while True:
            try:
                fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
                break
            except OSError as exc:
                if exc.errno not in (errno.EWOULDBLOCK, errno.EAGAIN, errno.EACCES):
                    raise LedgerError(
                        f"could not acquire publish lock {lock}: {exc}"
                    ) from exc
                remaining = deadline - time.monotonic()
                if remaining <= 0:
                    raise PublishLockBusyError(
                        f"publish lock busy: {lock} remained busy for "
                        f"{time.monotonic() - started:.2f}s"
                    ) from exc
                time.sleep(min(LEDGER_LOCK_RETRY_INTERVAL_SECONDS, remaining))
        yield
    finally:
        with suppress(OSError):
            fcntl.flock(fd, fcntl.LOCK_UN)
        with suppress(OSError):
            os.close(fd)


def _enumerate_orphan_parts(spool: Path) -> tuple[list[Path], bool]:
    """Return old dot-prefixed ``.part`` files, and whether the scan was complete.

    The flag exists because a part whose ``stat`` raises is DROPPED from the
    list, and a caller cannot tell that apart from a spool that legitimately
    had nothing old in it. Warning and returning the survivors alone would make
    `merge-inbox` exit 0 while a published finding sat stranded -- the same
    "unreadable read as empty" failure the `iterdir` branch below already
    refuses, one level further in. `_adopt_orphan_parts` treats every other
    per-part `OSError` exactly this way (warn, skip that part, fail the sweep),
    so this keeps the batch working on the parts it can still adopt instead of
    refusing all of them for one bad entry.
    """
    try:
        entries = sorted(spool.iterdir())
    except FileNotFoundError as exc:
        if _entry_state(spool) != _ENTRY_BROKEN:
            return [], True
        errno_name = _errno_name(exc)
        raise LedgerError(
            f"could not enumerate findings spool {spool} ({errno_name}): {exc}"
        ) from exc
    except OSError as exc:
        errno_name = _errno_name(exc)
        raise LedgerError(
            f"could not enumerate findings spool {spool} ({errno_name}): {exc}"
        ) from exc
    cutoff = time.time() - ORPHAN_PART_GRACE_SECONDS
    orphans: list[Path] = []
    complete = True
    for path in entries:
        if not path.name.startswith(".") or not path.name.endswith(".part"):
            continue
        try:
            if path.stat().st_mtime <= cutoff:
                orphans.append(path)
        except OSError as exc:
            print(
                f"WARN could not stat orphan part {path}: {exc}",
                file=sys.stderr,
            )
            complete = False
            continue
    return orphans, complete


def _adopt_orphan_parts(spool: Path, receipt_index: ReceiptIndex | None = None) -> bool:
    """Publish old completed parts without deleting an entry on failure."""
    success = True
    try:
        orphan_parts, enumerated_completely = _enumerate_orphan_parts(spool)
    except LedgerError as exc:
        print(f"FAIL {exc}", file=sys.stderr)
        return False
    success = enumerated_completely
    if receipt_index is None:
        digests: set[str] = set()
        for part in orphan_parts:
            try:
                entry = part.read_text(encoding="utf-8")
            except _READ_ERRORS:
                continue
            digests.add(hashlib.sha256(entry.encode("utf-8")).hexdigest())
        try:
            receipt_index = _receipt_index(spool, digests)
        except LedgerError as exc:
            print(f"FAIL {exc}", file=sys.stderr)
            return False
    for part in orphan_parts:
        try:
            if part.stat().st_nlink > 1:
                part.unlink()
                print(
                    f"NOTE cleaned published twin {part}",
                    file=sys.stderr,
                )
                continue
        except FileNotFoundError:
            continue
        except OSError as exc:
            print(f"WARN could not inspect orphan {part}: {exc}", file=sys.stderr)
            success = False
            continue

        try:
            entry = part.read_text(encoding="utf-8")
        except (OSError, UnicodeError) as exc:
            print(f"FAIL could not read orphan {part}: {exc}", file=sys.stderr)
            success = False
            continue
        digest = hashlib.sha256(entry.encode("utf-8")).hexdigest()
        stem = part.name[1 : -len(".part")]
        indexed_receipt = receipt_index.by_part.get(part.name)
        if indexed_receipt is None:
            bare_name = f"{digest}.json"
            bare_receipt = receipt_index.by_name.get(bare_name)
            if bare_receipt is None or bare_receipt[1]["published"] == f"{stem}.md":
                indexed_receipt = bare_receipt
        if indexed_receipt is None:
            receipt_path = _receipt_path(spool, entry)
            receipt = None
        else:
            receipt_path, receipt = indexed_receipt
        if receipt is not None and receipt["state"] in {"published", "merged", "quarantined"}:
            accounted_as = receipt.get("id", receipt.get("refused", receipt["published"]))
            try:
                part.unlink()
            except OSError as exc:
                print(
                    f"FAIL receipt {receipt_path} accounts for orphan {part} as "
                    f"{accounted_as}, but the part could not be removed: {exc}",
                    file=sys.stderr,
                )
                success = False
                continue
            print(
                f"NOTE removed accounted orphan {part}; receipt {receipt_path} "
                f"records {accounted_as}",
                file=sys.stderr,
            )
            continue

        def candidate_for(attempt: int, *, part_stem: str = stem) -> Path:
            suffix = "" if attempt == 0 else f"-{_unique_suffix()}"
            return spool / f"{part_stem}{suffix}.md"

        def record_publishing(
            candidate: Path,
            *,
            publishing_receipt: dict[str, str] | None = receipt,
            publishing_receipt_path: Path = receipt_path,
        ) -> None:
            _record_publishing(publishing_receipt_path, publishing_receipt, candidate)

        try:
            adopted = _link_with_retries(part, candidate_for, record_publishing)
            _fsync_directory(spool)
            if receipt is not None and receipt["state"] == "publishing":
                receipt["state"] = "published"
                receipt["published"] = adopted.name
                _write_receipt(
                    receipt_path, _published_receipt_record(adopted.name, receipt)
                )
            if receipt is not None:
                receipt_index.by_filing.setdefault((digest, adopted.name), []).append(
                    (receipt_path, receipt)
                )
        except (LedgerError, OSError) as exc:
            print(f"FAIL could not adopt orphan {part}: {exc}", file=sys.stderr)
            success = False
            continue
        try:
            part.unlink()
        except OSError as exc:
            print(
                f"FAIL adopted orphan {part} as {adopted}, but could not remove the "
                f"part name: {exc}",
                file=sys.stderr,
            )
            success = False
        print(f"NOTE adopted orphan {part} as {adopted}", file=sys.stderr)
    return success


def _remove_consumed_published_twin(spool: Path, published: Path) -> None:
    """Remove a part hard-linked to a published file as that file is claimed."""
    twin = spool / f".{published.stem}.part"
    try:
        if twin.stat().st_nlink > 1:
            twin.unlink()
    except FileNotFoundError:
        return
    except OSError as exc:
        raise LedgerError(
            f"could not remove consumed published twin {twin}: {exc}"
        ) from exc


def _sweep_scratch(
    directory: Path, owns_target: Callable[[str], bool]
) -> None:
    """Remove expired generated scratch for targets owned by the caller."""
    try:
        entries = list(directory.iterdir())
    except OSError:
        return
    cutoff = time.time() - SCRATCH_GRACE_SECONDS
    for path in entries:
        match = _GENERATED_SCRATCH_RE.fullmatch(path.name)
        if match is None or not owns_target(match.group("target")):
            continue
        try:
            if path.stat().st_mtime > cutoff:
                continue
            path.unlink()
        except OSError:
            continue


# ==== src/findings/locks.py: The per-ledger writer lock and the consumer drain lock.

# Before publishing, a filer checks whether the drain holds the ledger to decide
# whether deferred-claim preconditions apply. After publishing, it takes a shared
# non-blocking flock to choose between drain-owned merging and merging itself. The
# environment override keeps that branch testable without ever consulting the
# real drain lock.
DRAIN_LOCK_ENV = "FINDINGS_DRAIN_LOCK"

# Ledger writers may wait for the exact-byte pre-commit hook and its termination
# grace period. Keep this above both those bounds so a hook never races another
# writer's read or worktree restoration.
LEDGER_LOCK_WAIT_SECONDS = 660.0

CLONE_WIDE_ID_LOCK_NAME = "findings-id-alloc.lock"

DRAIN_LOCK_READ_BYTES = 4096
# What `drain-findings.sh` writes into the consumer lock once it has released the
# flock. With the flock already free, a decimal marker would read as a stale drain
# rather than a finished one, so the marker distinguishes "finished" from "died".
DRAIN_LOCK_RELEASED_MARKER = "released"
# scripts/with-drain-locks.sh records its maintenance fence in the consumer lock.
DRAIN_LOCK_FENCE_MARKER_PREFIX = "with-drain-locks "


def drain_lock_path(ctx: CommandContext, ledger: Path) -> Path:
    """Return the configured drain lock path.

    An explicit ledger keys the checkout containing the directory of the path given.
    The probe makes that path absolute but does not resolve symlinks. The CLI passes a
    canonical explicit ledger, so a symlinked tasks/findings.md belongs to the checkout
    holding the real file. Level 1 skips the ledger probe, and a failed probe falls back
    to the workspace.
    """
    configured = os.environ.get(DRAIN_LOCK_ENV)
    if configured:
        return Path(configured)
    if ctx.explicit_ledger and _impact_queue_enabled():
        # Level 1 preserves the supervisor's existing filing contract.
        root, _err = _probe_git_toplevel(cwd=Path(os.path.abspath(ledger)).parent)
        if root is not None:
            return _lock_for_root(root)
    return _lock_for_root(ctx.workspace.root)


def cmd_drain_status(ctx: CommandContext, args: argparse.Namespace) -> int:
    """Report whether a drain or maintenance fence holds the ledger's consumer lock.

    `file` and `/decide` agree that the consumer lock's kernel flock is the
    answer. Only `file` makes that answer durable by retaining its shared lock
    through a merge; this pure status query releases its probe immediately. The
    recorded PID is only a human diagnostic. An uncertain ownership probe fails
    open with exit 1 and an explicit warning. A lock proven held whose marker
    cannot be read reports an unidentified holder and returns 0.
    """
    lock = drain_lock_path(ctx, args.ledger)
    held, reason, unreadable = _drain_lock_state(lock)
    if held:
        try:
            with lock.open("rb") as stream:
                marker = stream.read(DRAIN_LOCK_READ_BYTES).decode(
                    "utf-8", errors="replace"
                ).strip()
        except OSError as exc:
            print(
                "consumer lock held by an unidentified holder "
                f"(could not read {lock}: {exc})"
            )
            return 0
        if marker.startswith(DRAIN_LOCK_FENCE_MARKER_PREFIX):
            pid = marker[len(DRAIN_LOCK_FENCE_MARKER_PREFIX):]
            print(
                f"drain locks held by with-drain-locks.sh (pid {pid}), "
                f"not a drain (lock {lock})"
            )
            return 0
        print(f"drain running (lock {lock})")
        return 0
    if unreadable:
        assert reason is not None
        print(f"no drain running — {reason}")
        return 1
    if reason is not None:
        print(f"no drain running — STALE lock {lock}: {reason}")
        return 1
    print("no drain running")
    return 1


def _id_allocation_test_point(stage: str) -> None:
    # Test-only file barrier, entirely inert without FINDINGS_TEST_ID_ALLOC_BARRIER.
    # Tests observe actual lock contention and pause writes or self-commits.
    barrier = os.environ.get("FINDINGS_TEST_ID_ALLOC_BARRIER")
    if barrier is None:
        return
    path = Path(barrier)
    path.with_suffix(f".{stage}").touch()
    if os.environ.get("FINDINGS_TEST_ID_ALLOC_PAUSE") == stage:
        while not path.with_suffix(".release").exists():
            time.sleep(TEST_BARRIER_POLL_SECONDS)


def ledger_lock_path(ledger: Path) -> Path:
    """Return the lock file path associated with a ledger."""
    resolved = _resolved_repo_path(ledger)
    return resolved.with_name(f"{resolved.name}.lock")


# Open file descriptors for ledger locks this process currently holds, keyed by
# `str(lock)` as passed to `acquire_ledger_lock`. The fd IS the lock -- `flock`
# is released when it is closed or the process dies -- so it has to outlive
# `acquire_ledger_lock`. Callers that need the fd (the drain's ledger-only
# rebase) go through `held_ledger_lock_fd`, not this dict.
_HELD_LEDGER_LOCKS: dict[str, int] = {}


def acquire_ledger_lock(
    lock: Path, wait_window_seconds: float | None = None
) -> tuple[bool, float]:
    """Take the ledger-wide writer lock, retrying for the requested window.

    Uses ``flock``, so **the kernel owns liveness**. A lock is released when its
    holder closes the descriptor or dies, by any means including SIGKILL -- there
    is no such thing as a stale lock here, and therefore no PID to record, no
    grace period to tune, no staleness to detect and no reclaim path to race.

    That is the entire reason for the primitive. Two hand-rolled protocols were
    tried first and both were wrong in the same way: acquisition was two steps
    (create, then record the owner), so the lock existed for a window with no
    readable owner, and every reader inside it had to guess from age -- which
    steals the lock of a writer that is merely paused. Rewriting the reclaim to
    be atomic only moved the race: checking that an owner is dead and removing
    its lock are still two steps, so a waiter can delete a lock a third process
    has already legitimately taken. `flock` deletes the question instead of
    answering it, and it is a primitive
    this repository already uses elsewhere for the same reason.

    Nothing writes the lock file either. Recording a PID required truncating a
    file identified only by its path, which was the mechanism that destroyed a
    ledger. A human who wants the holder can ask the kernel with ``fuser`` or
    ``lsof`` on the lock file; that answer is authoritative where a self-reported
    PID was not.
    """
    if wait_window_seconds is None:
        wait_window_seconds = LEDGER_LOCK_WAIT_SECONDS
    started = time.monotonic()
    deadline = started + wait_window_seconds
    while True:
        try:
            fd = os.open(lock, os.O_CREAT | os.O_RDWR | os.O_NOFOLLOW, 0o644)
        except OSError as exc:
            if exc.errno == errno.ELOOP:
                # A symlink is not a lock this code creates. Following it would
                # take the flock on an unrelated inode, so treat this hostile
                # path as busy without cleanup or retrying; it cannot clear
                # itself during the retry window.
                return False, time.monotonic() - started
            if not isinstance(exc, IsADirectoryError):
                raise LedgerError(f"could not open ledger lock {lock}: {exc}") from exc
            # A lock left behind by the pre-flock protocol, which used a
            # directory. It can only be a corpse: nothing creates one any more.
            #
            # Reproduced 2026-08-21: `acquire_ledger_lock` on a
            # `findings.md.lock/` containing `pid` returned False after 1.00s.
            # Remove only the legacy protocol's regular, non-symlink `pid` file.
            # A symlink at the lock path is left untouched: iterating it could
            # delete files in the directory it targets. Any other child keeps
            # `rmdir` failing rather than sweeping an unrelated path.
            if not lock.is_symlink():
                pid = lock / "pid"
                with suppress(OSError):
                    if pid.is_file() and not pid.is_symlink():
                        pid.unlink()
                with suppress(OSError):
                    os.rmdir(lock)
            if time.monotonic() >= deadline:
                return False, time.monotonic() - started
            continue
        try:
            link_count = os.fstat(fd).st_nlink
        except OSError as exc:
            with suppress(OSError):
                os.close(fd)
            raise LedgerError(f"could not inspect ledger lock {lock}: {exc}") from exc
        if link_count != 1:
            # Check the inode actually opened: multiple links mean another path
            # aliases this file, so taking the flock would make an unrelated
            # process block on that inode. A hostile path gets no cleanup or
            # retry; it cannot clear itself.
            os.close(fd)
            return False, time.monotonic() - started
        try:
            fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except OSError as exc:
            with suppress(OSError):
                os.close(fd)
            if exc.errno not in {
                errno.EWOULDBLOCK,
                errno.EAGAIN,
                errno.EACCES,
            }:
                # `OSError.errno` is Optional. A None errno is not one of the
                # contention codes above, so it already routes here — it just
                # cannot be looked up by name, which `_errno_name` handles.
                errno_name = _errno_name(exc)
                raise LedgerError(
                    f"could not acquire ledger lock {lock}: {errno_name} ({exc})"
                ) from exc
            if lock.name == CLONE_WIDE_ID_LOCK_NAME:
                _id_allocation_test_point("waiting")
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                return False, time.monotonic() - started
            time.sleep(min(LEDGER_LOCK_RETRY_INTERVAL_SECONDS, remaining))
            continue
        _HELD_LEDGER_LOCKS[str(lock)] = fd
        return True, time.monotonic() - started


def held_ledger_lock_fd(lock: Path) -> int | None:
    """Return this process's open flock descriptor for ``lock``, or ``None``.

    The descriptor *is* the lock. Handing it to a child via ``pass_fds`` keeps
    the fence after this process dies, including SIGKILL. ``None`` means this
    process does not currently hold ``lock``; the lookup key is ``str(lock)`` as
    passed to ``acquire_ledger_lock``.
    """
    return _HELD_LEDGER_LOCKS.get(str(lock))


def release_ledger_lock(lock: Path) -> None:
    """Release the ledger-wide writer lock if this process holds it.

    **The lock file is deliberately left on disk.** Removing it is the classic
    way to break a `flock`: unlink and a waiting process that already opened the
    old inode ends up holding a lock nobody else can see, while the next arrival
    creates a fresh file and locks that -- two owners, on two inodes, of one
    logical lock. Keeping the file makes the inode stable and the exclusion
    total. It costs one empty file beside the ledger, which `.gitignore` covers
    so it cannot dirty the tree a drain checks.
    """
    fd = _HELD_LEDGER_LOCKS.pop(str(lock), None)
    if fd is None:
        return
    with suppress(OSError):
        fcntl.flock(fd, fcntl.LOCK_UN)
    with suppress(OSError):
        os.close(fd)


def _acquire_command_lock(
    ctx: CommandContext, lock: Path, wait_window_seconds: float | None = None
) -> tuple[bool, float]:
    """Take a ledger lock, or go on under the one this command kept for its commit."""
    if str(lock) not in ctx.deferred_locks:
        return acquire_ledger_lock(lock, wait_window_seconds=wait_window_seconds)
    if held_ledger_lock_fd(lock) is None:
        raise LedgerError(f"deferred ledger lock {lock} is no longer held")
    return True, 0.0


def _release_command_lock(ctx: CommandContext, lock: Path) -> None:
    """Release a ledger lock, unless the commit this command owes still needs it.

    The lock of the intent's ledger stays held until `main` has attempted that commit.
    """
    if held_ledger_lock_fd(lock) is None:
        ctx.deferred_locks.discard(str(lock))
    elif ctx.intent is not None and lock == ledger_lock_path(ctx.intent.ledger):
        ctx.deferred_locks.add(str(lock))
    elif str(lock) not in ctx.deferred_locks:
        release_ledger_lock(lock)


def _release_command_lock_now(ctx: CommandContext, lock: Path) -> None:
    """Release a ledger lock now, deferred or not."""
    ctx.deferred_locks.discard(str(lock))
    release_ledger_lock(lock)


def _release_commit_locks(ctx: CommandContext, intent: LedgerCommitIntent) -> None:
    """Release ledger ownership, then its allocation fence, after self-commit."""
    lock = ledger_lock_path(intent.ledger)
    try:
        if str(lock) in ctx.deferred_locks:
            _release_command_lock_now(ctx, lock)
    finally:
        if intent.allocation_lock is not None:
            _release_command_lock_now(ctx, intent.allocation_lock)


def _write_if_unchanged(
    ctx: CommandContext,
    path: Path,
    expected: str,
    candidate: str,
    *,
    durable_directory: bool = False,
) -> None:
    """Write ``candidate`` only if ``path`` still contains ``expected``.

    An unchanged candidate still performs the compare, so a concurrent direct
    edit refuses before the caller releases its claim, but it never replaces the
    file: a replacement would register a commit attempt for a write that changed
    nothing.
    """
    current = _read_ledger_text(ctx, path)
    if current != expected:
        raise LedgerError(
            f"ledger {path} changed after it was read; refusing to overwrite it"
        )
    if candidate == expected:
        return
    _id_allocation_test_point("write")
    _atomic_write(
        path, candidate, durable_directory=durable_directory,
        on_replace=lambda: _note_ledger_replacement(ctx, path, candidate),
    )


def _drain_lock_marker_reason(contents: bytes) -> str | None:
    """Classify the diagnostic marker stored in a free consumer lock."""
    marker = contents.decode("utf-8").strip()
    if not marker or marker == DRAIN_LOCK_RELEASED_MARKER:
        return None
    if _impact_queue_enabled() and marker.startswith(DRAIN_LOCK_FENCE_MARKER_PREFIX):
        pid = marker[len(DRAIN_LOCK_FENCE_MARKER_PREFIX):]
        return f"no process holds it; the last with-drain-locks.sh holder recorded pid {pid}"
    if marker.isdecimal():
        return f"no process holds it; the last owner recorded pid {marker}"
    return f"no process holds it and its contents are not a pid: {marker!r}"


def _drain_lock_state(lock: Path) -> tuple[bool, str | None, bool]:
    """Return kernel ownership, a leftover marker reason, and read uncertainty.

    The consumer lock is a shared flock owned by ``drain-findings.sh``. The
    recorded PID is diagnostic only: this reader never asks the kernel whether
    that process is alive. A decimal marker is therefore stale when the flock
    is free, while ``released`` and an empty marker are ordinary free states.
    The third position distinguishes a free lock whose contents could not be
    read from a confidently free lock; callers must not turn the former into a
    stale-lock claim.

    This deliberately fail-open diagnostic is the contract recorded by
    ``f-20260822-17`` and the supersession of ``d-20260819-04``: a filer may
    proceed after an unreadable diagnostic, but it must say that the lock could
    not be read.
    """
    try:
        fd = os.open(lock, os.O_RDONLY)
    except FileNotFoundError:
        return False, None, False
    except (OSError, UnicodeError) as exc:
        return False, f"could not read {lock}: {exc}", True

    try:
        try:
            fcntl.flock(fd, fcntl.LOCK_SH | fcntl.LOCK_NB)
        except OSError as exc:
            if exc.errno in (errno.EWOULDBLOCK, errno.EAGAIN):
                return True, None, False
            return False, f"could not read {lock}: {exc}", True

        try:
            fcntl.flock(fd, fcntl.LOCK_UN)
        except OSError as exc:
            return False, f"could not read {lock}: {exc}", True

        try:
            os.lseek(fd, 0, os.SEEK_SET)
            reason = _drain_lock_marker_reason(os.read(fd, DRAIN_LOCK_READ_BYTES))
        except (OSError, UnicodeError) as exc:
            return False, f"could not read {lock}: {exc}", True
    finally:
        with suppress(OSError):
            os.close(fd)

    return False, reason, False


@dataclass(frozen=True)
class ConsumerLockFailure:
    """Why the consumer lock could not be tried at all, unlike a lock the drain holds."""

    message: str
    error: OSError


def _try_consumer_lock(
    ctx: CommandContext, ledger: Path
) -> tuple[int | None, Path, ConsumerLockFailure | None]:
    """Take the drain's shared consumer lock without waiting.

    The returned descriptor is kept by ``main`` until the exact ledger commit
    helper has finished. A busy drain is a normal retryable outcome; path and
    filesystem failures are reported separately so callers do not mistake a
    broken lock path for a live drain.
    """
    lock = drain_lock_path(ctx, ledger)
    try:
        fd = os.open(lock, os.O_CREAT | os.O_RDWR | os.O_NOFOLLOW, 0o644)
    except OSError as exc:
        return None, lock, ConsumerLockFailure(
            f"could not open consumer lock {lock}: {exc}", exc
        )
    try:
        fcntl.flock(fd, fcntl.LOCK_SH | fcntl.LOCK_NB)
    except OSError as exc:
        with suppress(OSError):
            os.close(fd)
        if exc.errno in (errno.EWOULDBLOCK, errno.EAGAIN):
            return None, lock, None
        return None, lock, ConsumerLockFailure(
            f"could not acquire consumer lock {lock}: {exc}", exc
        )
    return fd, lock, None


def _release_consumer_lock(ctx: CommandContext) -> None:
    fd = ctx.consumer_lock_fd
    if fd is None:
        return
    with suppress(OSError):
        fcntl.flock(fd, fcntl.LOCK_UN)
    with suppress(OSError):
        os.close(fd)
    ctx.consumer_lock_fd = None


# Poll interval for inert test-only barriers.
TEST_BARRIER_POLL_SECONDS = 0.01


# ==== src/findings/ids.py: Allocation of finding and decision ids across every branch of the clone.

# Vendored capability marker checked before allocating beside branch worktrees.
CLONE_WIDE_ID_ALLOCATION_CAPABILITY = "findings-clone-wide-id-allocation-v2"

CLONE_WIDE_ID_RESERVATIONS_NAME = "findings-id-reservations"
CLONE_ID_COLLECTION_MAX_RESTARTS = 3

# The checkout each clone-wide id fence held by this process was taken for, by lock path.
# Like the held ledger locks it belongs to the process, not to one command: the drain
# holds the fence while it calls `renumber_unpublished`, which enters it again.
_HELD_ID_FENCES: dict[str, Path] = {}
CLONE_WIDE_WRITER_PATH = "scripts/findings.py"


@dataclass
class MergeResult:
    returncode: int
    assigned_by_file: dict[Path, list[str]] = field(default_factory=dict)


def _spool_file_date(path: Path, legacy: Path | None) -> str:
    """Return the `YYYYMMDD` a spool file was filed on, from its own name.

    The `ID` field records the date a finding was *filed*, not the date a drain
    got round to merging it, and the contract already makes every spool file
    LEAD with its filing timestamp, `<YYYYMMDD-HHMMSS>-` followed by whatever
    `_unique_suffix` appends. So the name is the record. Only the leading date is
    read here; the rest exists to keep two publishers from colliding.

    **A name that does not carry one is refused, not quietly dated today.** The
    id is stable forever, so a wrong date is a permanent wrong record — and the
    silent version of that is the worst shape it can take, because the merge
    exits 0 and nothing ever contradicts it. The single exception is the legacy
    single-file inbox, which predates the naming contract and genuinely has no
    timestamp to read.
    """
    if legacy is not None and path.name == legacy.name:
        return f"{datetime.now().astimezone():%Y%m%d}"
    prefix = path.name.split("-", 1)[0]
    if len(prefix) == ID_DATE_LEN and prefix.isdigit():
        return prefix
    raise LedgerError(
        f"spool file {path.name} does not start with a YYYYMMDD- filing date, so "
        "the finding's id would silently record the wrong day. Rename it to "
        "<YYYYMMDD-HHMMSS>-<pid>.md"
    )


def assign_pending_ids(text: str, date: str, taken: set[str]) -> tuple[str, list[str]]:
    """Replace every `f-PENDING` header id in `text` with a free sequential id.

    **The merger allocates, because it is the only writer that can.** A filing
    session cannot read the ledger and pick `max + 1` without racing every other
    filing session doing the same: both read `05`, both write `06`, and the merge
    then refuses a batch containing a third party's perfectly good finding. The
    merger holds the ledger lock and sees the whole batch at once, so allocation
    here is the only point where an id can be handed out exactly once. That is
    also why `f-PENDING` is the required form in the spool rather than merely a
    tolerated one.

    `taken` is mutated so ids stay unique across the files of one batch as well
    as against the ledger. Fenced lines are skipped: an entry quoting a header as
    an example must not have that example silently allocated a real id.

    Returns the rewritten text and the ids handed out, in order. The caller
    reports them: a filing session that published to a drain cannot learn its id,
    so the merge output is the place that mapping is recorded — and deriving it by
    re-scanning the merged text afterwards would re-list pre-assigned ids and
    fenced examples as though this run had allocated them.
    """
    return _allocate_pending(
        text,
        "f",
        date,
        taken,
        PENDING_ID,
        lambda value: _unfenced_header_matches(value)[:2],
    )


def _next_high_water_id(prefix: str, date: str, taken: set[str]) -> str:
    """Return and take the id after the highest one `date` has used; gaps stay gaps."""
    used = sorted(
        int(identifier.rsplit("-", 1)[1])
        for identifier in taken
        if identifier.startswith(f"{prefix}-{date}-")
    )
    seq = (used[-1] + 1) if used else 1
    candidate = f"{prefix}-{date}-{seq:0{ID_SEQ_MIN_DIGITS}d}"
    taken.add(candidate)
    return candidate


def _allocate_pending(
    text: str,
    prefix: str,
    date: str,
    taken: set[str],
    pending_token: str,
    locate: Callable[[str], tuple[list[str], list[tuple[int, int, re.Match[str]]]]],
) -> tuple[str, list[str]]:
    """Allocate high-water ids for either ledger's pending headings."""
    lines, matches = locate(text)
    assigned: list[str] = []
    for heading_idx, idx, match in matches:
        if match.group("id") != pending_token:
            continue
        candidate = _next_high_water_id(prefix, date, taken)
        assigned.append(candidate)
        lines[idx] = lines[idx].replace(pending_token, candidate, 1)
        if prefix == "f":
            lines[heading_idx] = re.sub(
                r"^( {0,3}### )f-PENDING(?: — | - )",
                r"\g<1>",
                lines[heading_idx],
                count=1,
            )
    return "\n".join(lines), assigned


def _clone_id_allocation_root(ctx: CommandContext, ledger: Path) -> Path | None:
    """Explicit paths and ledgers outside the workspace keep their isolated write protocol."""
    workspace = ctx.workspace
    if ctx.explicit_allocation_paths or _canonical_ledger_path(ledger) not in {
        _canonical_ledger_path(workspace.ledger), _canonical_ledger_path(workspace.decisions),
    }:
        return None
    return workspace.root


def _clone_id_fence_lock(root: Path) -> Path:
    return _git_common_directory(
        root, "could not locate the shared Git directory for ledger id allocation"
    ) / CLONE_WIDE_ID_LOCK_NAME


class CloneIdAllocationBusy(LedgerError):
    """The clone-wide allocation fence is held or unsafe to acquire."""


@contextmanager
def _id_allocation_fence(
    ctx: CommandContext, ledger: Path, *, wait_window_seconds: float | None = None,
) -> Iterator[Path | None]:
    """Fence writes and commits before ledger locks, nesting within one clone."""
    root = _clone_id_allocation_root(ctx, ledger)
    if root is None:
        yield None
        return
    lock = _clone_id_fence_lock(root)
    key = str(lock)
    registry = lock.parent / CLONE_WIDE_ID_RESERVATIONS_NAME
    outer_registry = ctx.id_reservations
    held_root = _HELD_ID_FENCES.get(key)
    if held_root is not None:
        if held_ledger_lock_fd(lock) is None:
            raise LedgerError(f"clone-wide ledger id fence {lock} is no longer held")
        ctx.id_reservations = registry
        try:
            yield held_root
        finally:
            ctx.id_reservations = outer_registry
        return
    acquired, waited = _acquire_command_lock(ctx, lock, wait_window_seconds)
    if not acquired:
        raise CloneIdAllocationBusy(f"clone-wide ledger id lock {lock} busy (waited {waited:.2f}s)")
    _HELD_ID_FENCES[key] = root
    try:
        try:
            registry.mkdir(exist_ok=True)
        except OSError as exc:
            raise LedgerError(f"could not open id reservation registry {registry}: {exc}") from exc
        ctx.id_reservations = registry
        yield root
    finally:
        del _HELD_ID_FENCES[key]
        ctx.id_reservations = outer_registry
        intent = ctx.intent
        if intent is not None and intent.replaced and os.environ.get(LEDGER_COMMIT_ENV) != "0":
            # A commit hook can temporarily hide the working allocation. Keep
            # the outer fence until main has attempted the exact-byte commit.
            intent.allocation_lock = lock
            ctx.deferred_locks.add(key)
        else:
            _release_command_lock_now(ctx, lock)


@contextmanager
def _clone_id_allocation_scope(
    ledger: Path, *, wait_window_seconds: float | None = None,
) -> Iterator[Path | None]:
    """Take the fence for an in-process caller, whose working directory names the checkout."""
    root, _err = _probe_git_toplevel()
    if root is None:
        yield None
        return
    with _id_allocation_fence(
        CommandContext(Workspace(root)), ledger, wait_window_seconds=wait_window_seconds
    ) as held_root:
        yield held_root


def _allocation_blob_ids(root: Path, ref: str, relative: str, kind: str) -> set[str]:
    """Read identities from a present blob, allowing a ledger not yet tracked."""
    blob = _head_file_blob(root, ref, relative, strict=True)
    if blob is None:
        return set()
    try:
        text = _allocation_git(root, "cat-file", "blob", blob).stdout
    except LedgerError as exc:
        raise LedgerError(f"could not read {root} {ref}:{relative}: {exc}") from exc
    return set(_ledger_content(text, kind, strict=False)[0])


def _allocation_worktree_git_directory(worktree: Path) -> Path:
    """Resolve a live checkout's own metadata, refusing an uninspectable rebase."""
    marker = worktree / ".git"
    try:
        if marker.is_dir():
            return marker.resolve(strict=True)
        text = marker.read_text(encoding="utf-8").strip()
        if not text.startswith("gitdir: ") or not text[8:]:
            raise ValueError(f"invalid gitdir marker {marker}")
        directory = Path(text[8:])
        if not directory.is_absolute():
            directory = worktree / directory
        directory = directory.resolve(strict=True)
        if not directory.is_dir():
            raise ValueError(f"not a Git directory: {directory}")
        return directory
    except (OSError, UnicodeError, ValueError, RuntimeError) as exc:
        raise LedgerError(f"could not resolve Git directory for worktree {worktree}: {exc}") from exc


def _allocation_orig_head(path: Path) -> str | None:
    """Snapshot rebase metadata, allowing only an absent file to mean no rebase."""
    try:
        return path.read_text(encoding="utf-8")
    except FileNotFoundError:
        return None
    except (OSError, UnicodeError) as exc:
        raise LedgerError(f"could not read rebase original head {path}: {exc}") from exc


def _clone_allocation_ids(
    root: Path | None, ledger: Path, *, retained: Collection[str] = (),
    own_claim: Path | None = None,
) -> set[str]:
    """Collect working, committed, branch, rebase, claimed and upstream ids under the clone lock.

    Reads here deliberately bypass the own-ledger rollback guard: a sibling's
    temporarily shortened working file is covered by its committed HEAD blob.
    Receipt replay never calls this function and therefore mints no new ids.
    """
    if root is None:
        return set()
    for _restart in range(CLONE_ID_COLLECTION_MAX_RESTARTS + 1):
        identifiers = _clone_allocation_ids_once(
            root, ledger, retained=retained, own_claim=own_claim,
        )
        if identifiers is not None:
            return identifiers
    registry = _git_common_directory(
        root, "could not locate the shared Git directory for id reservations"
    ) / CLONE_WIDE_ID_RESERVATIONS_NAME
    raise LedgerError(
        f"clone id snapshot for id reservation registry {registry} kept changing during collection "
        f"after {CLONE_ID_COLLECTION_MAX_RESTARTS} restarts"
    )


def _clone_allocation_ids_once(
    root: Path, ledger: Path, *, retained: Collection[str], own_claim: Path | None,
) -> set[str] | None:
    """Return None when a source change invalidates this entire snapshot."""
    relative = next(
        relative for relative in MERGE_DRIVER_LEDGERS
        if _canonical_ledger_path(root / relative) == _canonical_ledger_path(ledger)
    )
    kind = MERGE_DRIVER_LEDGERS[relative]
    listing = _allocation_git(root, "worktree", "list", "--porcelain", "-z")
    branch_arguments = ("for-each-ref", "--format=%(objectname) %(refname)", "refs/heads")
    branches = _allocation_git(root, *branch_arguments).stdout
    taken: set[str] = set()
    offenders: list[Path] = []
    current_branch: str | None = None
    retained_ids = set(retained)
    working_ledgers: dict[Path, str | None] = {}
    orig_heads: dict[Path, str | None] = {}
    committed_ids: dict[str, set[str]] = {}
    current_head: str | None = None

    def commit_ids(commit: str, source: object) -> set[str]:
        if commit not in committed_ids:
            try:
                committed_ids[commit] = _allocation_blob_ids(root, commit, relative, kind)
            except LedgerError as exc:
                raise LedgerError(f"could not read allocation source {source}: {exc}") from exc
        return committed_ids[commit]

    def include(
        ids: Collection[str], worktree: Path, source: object, *, check: bool = True,
    ) -> None:
        conflicts = retained_ids.intersection(ids) if check else set()
        if conflicts:
            raise LedgerError(
                f"retained id {sorted(conflicts)[0]} conflicts with worktree {worktree} ({source})"
            )
        taken.update(ids)

    for record in listing.stdout.split("\0\0"):
        fields = dict(field.partition(" ")[::2] for field in record.split("\0") if field)
        if not fields:
            continue
        if "worktree" not in fields:
            raise LedgerError(f"could not inspect worktrees of {root}: missing worktree path")
        worktree = Path(fields["worktree"])
        if "prunable" in fields or "bare" in fields:
            continue
        try:
            worktree.stat()
        except FileNotFoundError:
            continue
        except OSError as exc:
            raise LedgerError(f"could not inspect worktree {worktree}: {exc}") from exc
        if worktree.resolve() == root.resolve():
            current_branch = fields.get("branch")
            current_head = fields.get("HEAD")
        if "branch" in fields and worktree.resolve() != root.resolve():
            writer = worktree / CLONE_WIDE_WRITER_PATH
            try:
                writer_text = writer.read_text(encoding="utf-8")
            except FileNotFoundError:
                writer_text = None  # No writer in this checkout to race allocation.
            except (OSError, UnicodeError) as exc:
                raise LedgerError(f"could not read worktree writer {writer}: {exc}") from exc
            if writer_text is not None and CLONE_WIDE_ID_ALLOCATION_CAPABILITY not in writer_text:
                offenders.append(worktree)
        path = worktree / relative
        text = _allocation_working_ledger(path)
        working_ledgers[path] = text
        if text is not None:
            include(
                _ledger_content(text, kind, strict=False)[0], worktree, path,
                check=worktree.resolve() != root.resolve(),
            )
        head = fields.get("HEAD")
        if head is None:
            raise LedgerError(f"could not inspect worktree {worktree}: missing HEAD")
        if head.strip("0"):
            include(
                commit_ids(head, head), worktree, head,
                check=worktree.resolve() != root.resolve(),
            )
        directory = _allocation_worktree_git_directory(worktree)
        for backend in ("rebase-merge", "rebase-apply"):
            path = directory / backend / "orig-head"
            content = _allocation_orig_head(path)
            orig_heads[path] = content
            if content is None:
                continue
            commit = content.strip()
            if not re.fullmatch(r"(?:[0-9a-f]{40}|[0-9a-f]{64})", commit):
                raise LedgerError(f"could not read rebase original head {path}: invalid commit id")
            try:
                if _allocation_git(root, "cat-file", "-t", commit).stdout.strip() != "commit":
                    raise LedgerError("original head is not a commit")
                include(commit_ids(commit, path), worktree, path)
            except LedgerError as exc:
                raise LedgerError(f"could not read rebase original head {path}: {exc}") from exc
    for record in branches.splitlines():
        fields = record.split(" ")
        if (
            len(fields) != 2 or not fields[1].startswith("refs/heads/")
            or not re.fullmatch(r"(?:[0-9a-f]{40}|[0-9a-f]{64})", fields[0])
        ):
            raise LedgerError(f"could not inspect local branches of {root}: malformed ref {record!r}")
        commit, ref = fields
        include(commit_ids(commit, ref), root, ref, check=commit != current_head)
    registry = _git_common_directory(
        root, "could not locate the shared Git directory for id reservations"
    ) / CLONE_WIDE_ID_RESERVATIONS_NAME
    # v1 was never released, and the cutover inventory found no retained consumer claims before this registry.
    try:
        members = sorted(registry.iterdir())
    except OSError as exc:
        raise LedgerError(f"could not enumerate id reservation registry {registry}: {exc}") from exc
    for member in members:
        if member.suffix != ".json":
            continue  # Interrupted atomic-write scratch files reserve no intent.
        try:
            claim, identifiers = _read_id_reservation(member)
        except LedgerError as exc:
            if isinstance(exc.__cause__, FileNotFoundError):
                # Its ids may now live in a HEAD newer than our worktree list.
                return None
            raise
        if own_claim is not None and claim == own_claim.resolve():
            continue
        include(identifiers, claim.parent, member)
    # Detached HEAD has no branch and hence no configured branch upstream.
    if current_branch is not None:
        upstream = _allocation_git(
            root, "for-each-ref", "--format=%(upstream)", current_branch
        ).stdout.strip()
        if upstream:
            include(_allocation_blob_ids(root, upstream, relative, kind), root, upstream)
    # A finalizer can retire a reservation before enumeration even starts.
    # Accept the union only if the HEAD and branch inventories, rebase metadata
    # and every working ledger still match. This cannot detect a non-findings commit whose hook hides a
    # ledger for the WHOLE collection, then fails with HEAD unchanged and the
    # file restored. Findings commits instead hold the allocation fence.
    if _allocation_git(root, "worktree", "list", "--porcelain", "-z").stdout != listing.stdout:
        return None
    if _allocation_git(root, *branch_arguments).stdout != branches:
        return None
    for path, content in orig_heads.items():
        if _allocation_orig_head(path) != content:
            return None
    for path, content in working_ledgers.items():
        if _allocation_working_ledger(path) != content:
            return None
    if offenders:
        # Warn only for the accepted snapshot, once even when collection restarts.
        print(
            "WARNING clone-wide ledger id allocation with incompatible branch worktrees:\n"
            + "\n".join(
                f"{path}: missing {CLONE_WIDE_ID_ALLOCATION_CAPABILITY}. "
                f"Run kit worktree remove {shlex.quote(str(path))} or rebase onto the adopting commit"
                for path in offenders
            )
            + "\nan older writer there can still reuse an id allocated here; "
            "check/merge detects it at integration",
            file=sys.stderr,
        )
    return taken


def _allocation_working_ledger(path: Path) -> str | None:
    try:
        return path.read_text(encoding="utf-8")
    except FileNotFoundError:
        return None  # An absent working file still contributes its HEAD ids.
    except (OSError, UnicodeError) as exc:
        raise LedgerError(f"could not read live worktree ledger {path}: {exc}") from exc


def _read_id_reservation(path: Path) -> tuple[Path, set[str]]:
    """Refuse an unreadable or malformed member instead of omitting its ids."""
    try:
        record = json.loads(path.read_text(encoding="utf-8"))
        claim = record["claim"]
        identifiers = record["ids"]
        if (
            not isinstance(claim, str) or not Path(claim).is_absolute()
            or path.name != f"{_sha256_text(claim)}.json"
            or not isinstance(identifiers, list)
            or not all(isinstance(value, str) and ID_RE.fullmatch(value) for value in identifiers)
        ):
            raise ValueError("invalid claim or ids")
        return Path(claim), set(identifiers)
    except (OSError, UnicodeError, ValueError, KeyError, TypeError) as exc:
        raise LedgerError(f"could not read id reservation {path}: {exc}") from exc


def _set_claim_id_reservation(
    registry: Path | None, claim: Path, identifiers: Collection[str],
    *, retain_previous: bool = False,
) -> None:
    """Publish before intent persistence, release only after its durable update."""
    if registry is None:
        return  # Explicit ledger paths and non-Git writers retain their isolation.
    claim_name = str(claim.resolve())
    path = registry / f"{_sha256_text(claim_name)}.json"
    ids = set(identifiers) - {PENDING_ID}
    try:
        if retain_previous:
            try:
                path.stat()
            except FileNotFoundError:
                pass
            else:
                ids.update(_read_id_reservation(path)[1])
        if ids:
            _fsync_directory(registry.parent)
            _atomic_write(
                path, json.dumps({"claim": claim_name, "ids": sorted(ids)}, sort_keys=True),
                durable_directory=True,
            )
        else:
            path.unlink(missing_ok=True)
            _fsync_directory(registry)
    except OSError as exc:
        raise LedgerError(f"could not update id reservation {path}: {exc}") from exc


# ==== src/findings/citations.py: Resolve the decision and finding ids that ledger text cites.

def _citation_line_ordinal(
    entry: str,
    cited: str,
    line: str,
    duplicate_lines: dict[tuple[str, str, str], int],
    ordinals_on_line: dict[str, int],
) -> int:
    """Allocate one ordinal per identical source line and cited id."""
    ordinal = ordinals_on_line.get(cited)
    if ordinal is None:
        key = (entry, cited, line)
        ordinal = duplicate_lines.get(key, 0) + 1
        duplicate_lines[key] = ordinal
        ordinals_on_line[cited] = ordinal
    return ordinal


def _append_citation_occurrences(
    occurrences: list[CitationOccurrence],
    issues: list[str],
    pattern: re.Pattern[str],
    *,
    path: Path,
    source: str,
    entry: str,
    line_number: int,
    line: str,
    duplicate_lines: dict[tuple[str, str, str], int],
    ordinals_on_line: dict[str, int],
) -> None:
    """Append valid references while rejecting their complete malformed owners."""
    for match in pattern.finditer(line):
        owner = match.group("owner")
        cited = match.group("id")
        if owner is not None and SLUG_RE.fullmatch(owner) is None:
            issues.append(
                f"{path}:{line_number}: malformed citation qualifier for {cited}"
            )
            continue
        occurrences.append(
            CitationOccurrence(
                source,
                entry,
                cited,
                owner,
                line_number,
                line,
                _citation_line_ordinal(
                    entry, cited, line, duplicate_lines, ordinals_on_line
                ),
            )
        )


def _citation_occurrences(
    ledger: LedgerText, source: str, *, all_ids: bool = False
) -> tuple[list[CitationOccurrence], list[str]]:
    path, mask = ledger.path, ledger.fence_states
    occurrences: list[CitationOccurrence] = []
    issues: list[str] = []
    current_entry = ""
    pending_finding_heading = False
    duplicate_lines: dict[tuple[str, str, str], int] = {}
    for index, line in enumerate(ledger.lines):
        if mask[index] is not FenceState.OUTSIDE:
            continue
        if line.startswith(LEDGER_META_PREFIX):
            continue
        if source == "decisions":
            heading = DECISION_RE.match(line)
            if heading is not None:
                current_entry = heading.group("id")
                continue
            if line.startswith(("# ", "## ")):
                current_entry = ""
                continue
        else:
            if line.startswith("### "):
                pending_finding_heading = True
                current_entry = ""
                continue
            if pending_finding_heading:
                header_match = HEADER_RE.match(line)
                if header_match is not None:
                    current_entry = header_match.group("id")
                    pending_finding_heading = False
                    continue
            if line.startswith(("# ", "## ")):
                current_entry = ""
                continue
        if not current_entry:
            continue
        ordinals_on_line: dict[str, int] = {}

        _append_citation_occurrences(
            occurrences,
            issues,
            QUALIFIED_DECISION_RE,
            path=path,
            source=source,
            entry=current_entry,
            line_number=index + 1,
            line=line,
            duplicate_lines=duplicate_lines,
            ordinals_on_line=ordinals_on_line,
        )
        if all_ids or GOVERNS_RE.search(line) is not None:
            _append_citation_occurrences(
                occurrences,
                issues,
                QUALIFIED_FINDING_RE,
                path=path,
                source=source,
                entry=current_entry,
                line_number=index + 1,
                line=line,
                duplicate_lines=duplicate_lines,
                ordinals_on_line=ordinals_on_line,
            )
    return occurrences, issues


def _citation_context_key(data: dict[str, object]) -> tuple[object, ...]:
    return (
        data.get("source"),
        data.get("entry"),
        data.get("cited"),
        data.get("line_sha256"),
        data.get("occurrence"),
    )


def _occurrence_context_key(occurrence: CitationOccurrence) -> tuple[object, ...]:
    return (
        occurrence.source, occurrence.entry, occurrence.cited_id,
        _sha256_text(occurrence.line_text), occurrence.occurrence,
    )


def _occurrence_context(
    occurrence: CitationOccurrence, contexts: Mapping[tuple[object, ...], LedgerMeta],
) -> LedgerMeta | None:
    """Only unqualified citations can delegate ownership to a context."""
    return contexts.get(_occurrence_context_key(occurrence)) if occurrence.owner is None else None


def _citation_resolution(
    ledger: LedgerSnapshot, decisions: LedgerSnapshot, *, metadata_reported: bool = False
) -> tuple[dict[str, set[str]], list[str]]:
    """Map each entry to the local decisions it cites, and list the citation issues.

    The issues include malformed metadata of both ledgers, unless the caller sets
    ``metadata_reported`` because it lists them itself.
    """
    ledger_path, decisions_path = ledger.path, decisions.path
    finding_occurrences, issues = _citation_occurrences(ledger, "findings")
    decision_occurrences, decision_scan_issues = _citation_occurrences(decisions, "decisions")
    issues.extend(decision_scan_issues)
    decision_metadata, decision_metadata_issues = decisions.metadata_scan
    ledger_metadata, ledger_metadata_issues = ledger.metadata_scan
    if not metadata_reported:
        issues.extend(decision_metadata_issues)
        issues.extend(ledger_metadata_issues)
    for meta in ledger_metadata:
        if meta.data.get("kind") == CITATION_CONTEXT_KIND:
            issues.append(
                f"{ledger_path}:{meta.line}: citation-context declarations are "
                "allowed only in decisions.md"
            )
    contexts: dict[tuple[object, ...], LedgerMeta] = {}
    decision_mask = decisions.fence_states
    decision_entry_at_line: dict[int, str] = {}
    current_decision = ""
    for index, line in enumerate(decisions.lines):
        if decision_mask[index] is not FenceState.OUTSIDE:
            continue
        if (heading := DECISION_RE.match(line)) is not None:
            current_decision = heading.group("id")
        elif line.startswith(("# ", "## ")):
            current_decision = ""
        decision_entry_at_line[index + 1] = current_decision
    for meta in decision_metadata:
        if meta.data.get("kind") != CITATION_CONTEXT_KIND:
            continue
        if not decision_entry_at_line.get(meta.line):
            issues.append(
                f"{decisions_path}:{meta.line}: citation-context declaration "
                "must be inside a decision entry"
            )
            continue
        if _metadata_schema_issues(meta, decisions_path):
            continue
        key = _citation_context_key(meta.data)
        if key in contexts:
            issues.append(
                f"{decisions_path}:{meta.line}: duplicate or conflicting "
                "citation-context declaration"
            )
        else:
            contexts[key] = meta
    local_decisions = {decision.id for decision in decisions.decisions}
    local_findings = {finding.id for finding in ledger.parsed[0]}
    resolved: dict[str, set[str]] = {}
    used_contexts: set[tuple[object, ...]] = set()
    for occurrence in finding_occurrences + decision_occurrences:
        if occurrence.cited_id.startswith("f-"):
            if occurrence.owner not in {None, "local"}:
                continue
            if occurrence.cited_id not in local_findings:
                issues.append(
                    f"{(ledger_path if occurrence.source == 'findings' else decisions_path)}:"
                    f"{occurrence.line}: unknown local finding citation "
                    f"{occurrence.cited_id}"
                )
            continue
        if occurrence.owner not in {None, "local"}:
            continue
        key = _occurrence_context_key(occurrence)
        context = _occurrence_context(occurrence, contexts)
        if context is not None:
            used_contexts.add(key)
            if context.data.get("status") == "historical-error":
                corrections = cast(list[str], context.data["corrections"])
                missing = [value for value in corrections if value not in local_decisions]
                if missing:
                    issues.append(
                        f"{decisions_path}:{context.line}: citation-context has "
                        f"nonexistent correction ids {missing}"
                    )
                resolved.setdefault(occurrence.entry, set()).update(corrections)
            continue
        if occurrence.cited_id not in local_decisions:
            source_path = ledger_path if occurrence.source == "findings" else decisions_path
            issues.append(
                f"{source_path}:{occurrence.line}: unknown local decision citation "
                f"{occurrence.cited_id}"
            )
        else:
            resolved.setdefault(occurrence.entry, set()).add(occurrence.cited_id)
    for key, meta in contexts.items():
        if key not in used_contexts:
            issues.append(
                f"{decisions_path}:{meta.line}: unused citation-context declaration"
            )
    return resolved, issues


# ==== src/findings/ranking.py: Rank the queue: clusters, impact cells, follow-up escalation and summary counts.

FOLLOW_UP_ESCALATION_MIN = 3
ROOT_CLUSTER_MIN_CARRIERS = 2


@dataclass(frozen=True)
class SummaryBuckets:
    """One classification of a parsed ledger, for every counting consumer.

    Consumers that print or count human-facing classes read these fields
    instead of re-deriving them, so the overview, the drain's start screen and
    ``decisions`` cannot disagree about which finding waits on what.

    """

    total: int
    handled: int
    rejected: int
    open_: int
    pickable: tuple[Finding, ...]
    product: tuple[Finding, ...]
    preconditions: tuple[Finding, ...]
    external: tuple[Finding, ...]
    skipped_tooling: tuple[Finding, ...] = ()

    @property
    def answerable(self) -> tuple[Finding, ...]:
        return self.product

    @property
    def blocked(self) -> int:
        """Every open finding whose blocker is not ``none``."""
        return (
            len(self.product)
            + len(self.preconditions)
            + len(self.external)
        )


def summary_buckets(
    findings: list[Finding], *, exclude_tooling: bool = False,
    tooling_areas: Collection[str] = (),
) -> SummaryBuckets:
    """Classify parsed findings into the four blocker classes exactly once."""
    handled = 0
    rejected = 0
    open_findings: list[Finding] = []
    for finding in findings:
        if finding.status == "handled":
            handled += 1
        elif finding.status == "rejected":
            rejected += 1
        elif finding.status == "open":
            open_findings.append(finding)
    product = tuple(
        finding
        for finding in open_findings
        if finding.blocked in ANSWERABLE_BLOCKERS
    )
    preconditions = tuple(
        finding
        for finding in open_findings
        if classify_blocker(finding.blocked) == BLOCKER_PRECONDITION
    )
    external = tuple(
        finding
        for finding in open_findings
        if classify_blocker(finding.blocked) == BLOCKER_EXTERNAL
    )
    keys = _effective_queue_cluster_keys(
        findings, exclude_tooling=exclude_tooling, tooling_areas=tooling_areas
    )
    eligible = {
        finding.id for finding, key in zip(findings, keys, strict=True)
        if key is not None
    }
    return SummaryBuckets(
        total=len(findings),
        handled=handled,
        rejected=rejected,
        open_=len(open_findings),
        pickable=tuple(
            finding for finding in open_findings
            if finding.pickable and finding.id in eligible
        ),
        product=product,
        preconditions=preconditions,
        external=external,
        skipped_tooling=tuple(
            finding for finding in open_findings
            if finding.pickable and finding.id not in eligible
        ),
    )


def _summary_counts_line(buckets: SummaryBuckets) -> str:
    """The one counts line, byte-identical to the drain's historical summary.

    A declaring caller (the drain supervisor) keeps the historical
    "Felix precondition" wording; undeclared callers, i.e. people running
    `summary`, read "human precondition" (contract §7: lower declared levels
    keep old output).
    """
    level = supervisor_contract_level()
    precondition = (
        "human precondition"
        if level is None or level >= HUMAN_WORDING_CONTRACT_LEVEL
        else "Felix precondition"
    )

    def amount(count, singular, plural):
        return "%d %s" % (count, singular if count == 1 else plural)

    return "%s (%s, %s, %s); %s; %s (%s, %s, %s)" % (
        amount(buckets.total, "finding", "findings"),
        amount(buckets.handled, "handled", "handled"),
        amount(buckets.rejected, "rejected", "rejected"),
        amount(buckets.open_, "open", "open"),
        amount(len(buckets.pickable), "pickable finding", "pickable findings"),
        amount(buckets.blocked, "blocked finding", "blocked findings"),
        amount(len(buckets.product), "decision", "decisions"),
        amount(
            len(buckets.preconditions), precondition, precondition + "s"
        ),
        amount(
            len(buckets.external),
            "external/technical blocker",
            "external/technical blockers",
        ),
    )


def _effective_queue_cluster_keys(
    findings: list[Finding],
    *, exclude_tooling: bool = False, tooling_areas: Collection[str] = (),
    tooling_pin: str | None = None,
) -> list[tuple[str, str] | None]:
    """Apply the two-carrier Root rule once to every finding for queue grouping."""
    root_counts: dict[str, int] = {}
    for finding in findings:
        if finding.root != "-":
            root_counts[finding.root] = root_counts.get(finding.root, 0) + 1

    keys = [
        (
            ("root", finding.root)
            if finding.root != "-"
            and root_counts.get(finding.root, 0) >= ROOT_CLUSTER_MIN_CARRIERS
            else ("finding", finding.id)
        )
        for finding in findings
    ]
    if exclude_tooling:
        tooling_keys = {
            key for finding, key in zip(findings, keys, strict=True)
            if finding.status == "open"
            and finding.impact_class(tooling_areas)[0] == "tooling"
        }
        tooling_keys.difference_update(
            key for finding, key in zip(findings, keys, strict=True)
            if finding.status == "open"
            and finding.impact_class(tooling_areas)[0] != "tooling"
        )
        pinned_key = next(
            (key for finding, key in zip(findings, keys, strict=True)
             if finding.id == tooling_pin), None
        )
        if pinned_key is not None:
            tooling_keys.discard(pinned_key)
        for key in sorted(tooling_keys):
            skipped = [
                finding for finding, member_key in zip(findings, keys, strict=True)
                if member_key == key and finding.pickable
            ]
            if skipped:
                print(
                    f"skipped tooling {key[0]}:{key[1]} "
                    f"({len(skipped)} pickable finding(s))",
                    file=sys.stderr,
                )
        return [None if key in tooling_keys else key for key in keys]
    return keys


def _ranked_clusters(
    findings: list[Finding],
    *,
    excluded_ids: Collection[str] = (),
    tooling_areas: Collection[str] = (),
    exclude_tooling: bool = False,
    tooling_pin: str | None = None,
) -> tuple[
    list[tuple[tuple[str, str], list[Finding]]],
    list[Finding],
    dict[tuple[str, str], list[Finding]],
    dict[str, tuple[str, str]],
]:
    """Rank the queue for callers below IMPACT_QUEUE_CONTRACT_LEVEL. `_impact_cells` ranks it for all others."""
    queue_keys = _effective_queue_cluster_keys(
        findings, exclude_tooling=exclude_tooling, tooling_areas=tooling_areas,
        tooling_pin=tooling_pin,
    )

    grouped: dict[tuple[str, str], list[Finding]] = {}
    pickable: list[Finding] = []
    key_by_id: dict[str, tuple[str, str]] = {}
    excluded = set(excluded_ids)
    for finding, key in zip(findings, queue_keys, strict=True):
        is_pickable = finding.pickable
        if key is None or not is_pickable or finding.id in excluded:
            continue
        pickable.append(finding)
        key_by_id[finding.id] = key
        grouped.setdefault(key, []).append(finding)

    clusters = list(grouped.items())

    def sort_key(
        item: tuple[tuple[str, str], list[Finding]]
    ) -> tuple[int, tuple[str, int, str]]:
        (kind, _name), members = item
        return (0 if kind == "root" else 1, min(id_order(member.id) for member in members))

    clusters.sort(key=sort_key)
    return clusters, pickable, grouped, key_by_id


@dataclass
class ImpactCells:
    """One pin-independent queue partition, with its effective tiers and waiting carriers."""

    clusters: list[tuple[tuple[str, str], list[Finding]]]
    pickable: list[Finding]
    grouped: dict[tuple[str, str], list[Finding]]
    key_by_id: dict[str, tuple[str, str]]
    entries: dict[str, str]
    escalations: dict[str, tuple[str, list[str]]]
    waiting_builds: dict[str, Finding]


def _impact_cell_entry(members: list[Finding], cells: ImpactCells) -> str:
    """Use effective tiers consistently for cell filters and selected output."""
    return max((cells.entries[f.id] for f in members), key=ENTRY_RANK.__getitem__)


def _effective_follow_up_ids(value: str) -> set[str] | None:
    """Parse a complete replacement, distinguishing a clear from malformed prose."""
    value = value.strip()
    if value == "-":
        return set()
    if re.fullmatch(r"f-\d{8}-\d{2,}(?:[ \t]*,[ \t]*f-\d{8}-\d{2,})*", value):
        return {part.strip() for part in value.split(",")}
    return None


def _follow_up_ancestry(finding: Finding) -> tuple[bool, set[str]]:
    """Resolve membership and edges together, retaining legacy unions without a directive."""
    body = _unfenced_body(finding)
    if _effective_follow_up_enabled():
        for match in reversed(list(EFFECTIVE_FOLLOW_UP_RE.finditer(body))):
            parents = _effective_follow_up_ids(match.group("ids"))
            if parents is not None:
                return bool(parents), parents
    matches = list(FOLLOW_UP_RE.finditer(body))
    return bool(matches), {
        parent for match in matches
        for parent in re.findall(r"f-\d{8}-\d{2,}", match.group("ids"))
    }


def _follow_up_escalations(
    findings: list[Finding], root: Path
) -> dict[str, tuple[str, list[str]]]:
    """Find three lineage follow-ups on one full source path, cycle-safe and status-independent."""
    by_id = {finding.id: finding for finding in findings}
    links: dict[str, set[str]] = {fid: set() for fid in by_id}
    follow_ups: set[str] = set()
    for finding in findings:
        is_follow_up, parents = _follow_up_ancestry(finding)
        if is_follow_up:
            follow_ups.add(finding.id)
        for parent in parents:
            if parent in by_id:
                links[finding.id].add(parent)
                links[parent].add(finding.id)
    full_paths: dict[str, set[str]] = {}
    escalations: dict[str, tuple[str, list[str]]] = {}
    visited: set[str] = set()
    for fid in sorted(follow_ups):
        if fid in visited:
            continue
        lineage: set[str] = set()
        pending = [fid]
        while pending:
            current = pending.pop()
            if current in lineage:
                continue
            lineage.add(current)
            pending.extend(links[current] - lineage)
        visited.update(lineage)
        path_members: dict[str, list[str]] = {}
        for member in sorted(lineage & follow_ups):
            full_paths[member] = source_file_keys(by_id[member].paths(root))[0]
            for path in sorted(full_paths[member]):
                path_members.setdefault(path, []).append(member)
        for member in sorted(lineage & follow_ups):
            for path in sorted(full_paths[member]):
                if len(path_members[path]) >= FOLLOW_UP_ESCALATION_MIN:
                    escalations[member] = (path, sorted(lineage))
                    break
    return escalations


def _impact_cells(
    findings: list[Finding],
    root: Path,
    *,
    excluded_ids: Collection[str] = (),
    tooling_areas: Collection[str] = (),
    exclude_tooling: bool = False,
    tooling_pin: str | None = None,
) -> ImpactCells:
    """Keep one cell per evidenced Root, holding at most one effective build carrier."""
    escalations = _follow_up_escalations(findings, root)
    entries = {
        finding.id: "build" if finding.id in escalations else finding.entry
        for finding in findings
    }
    excluded = set(excluded_ids)
    grouped: dict[tuple[str, str], list[Finding]] = {}
    keys = _effective_queue_cluster_keys(
        findings, exclude_tooling=exclude_tooling, tooling_areas=tooling_areas,
        tooling_pin=tooling_pin,
    )
    for finding, key in zip(findings, keys, strict=True):
        if key is not None and finding.pickable and finding.id not in excluded:
            grouped.setdefault(key, []).append(finding)

    def member_order(finding: Finding) -> tuple[int, tuple[str, int, str]]:
        return (
            IMPACT_RANK.get(
                finding.impact_class(tooling_areas)[0], IMPACT_RANK["unclassified"]
            ),
            id_order(finding.id),
        )

    waiting_builds: dict[str, Finding] = {}
    for key, members in grouped.items():
        builds = sorted(
            (f for f in members if entries[f.id] == "build"), key=member_order
        )
        if key[0] == "root" and len(builds) > 1:
            for waiting in builds[1:]:
                waiting_builds[waiting.id] = builds[0]
            members = [f for f in members if f.id not in waiting_builds]
        anchor = min(members, key=member_order)
        grouped[key] = [
            anchor,
            *sorted((f for f in members if f.id != anchor.id), key=lambda f: id_order(f.id)),
        ]
    clusters = sorted(
        grouped.items(),
        key=lambda item: (
            member_order(item[1][0])[0],
            0 if item[0][0] == "root" else 1,
            id_order(item[1][0].id),
        ),
    )
    key_by_id = {finding.id: key for key, members in clusters for finding in members}
    pickable = [finding for finding in findings if finding.id in key_by_id]
    return ImpactCells(
        clusters, pickable, grouped, key_by_id, entries, escalations, waiting_builds
    )


# ==== src/findings/check.py: The check command, the build-ledger table and the merge-driver registration.

# The lock fences only a short `git config` repair, never a hook. Measured here:
# four-call repair median 2.17 ms idle, max 2.46 ms with 12 concurrent holders.
# Allow 11 four-call holders at 0.3 s per Git call (13.2 s), plus margin.
MERGE_DRIVER_CONFIG_LOCK_WAIT_SECONDS = 15.0

# The git merge driver for the two append-only ledgers. `.gitattributes` names
# the driver; the command can only live in the clone's own `.git/config`, so
# `check` installs it (`ensure_merge_driver`) and a fresh clone needs no hand.
MERGE_DRIVER_NAME = "ledger-append"
MERGE_DRIVER_COMMAND = "./scripts/findings.py merge-driver %O %A %B %P"
MERGE_DRIVER_DESCRIPTION = "validated ledger block merge (findings.py merge-driver)"
MERGE_DRIVER_CONFIG_LOCK_NAME = "findings-merge-driver-config.lock"

BUILD_LEDGER_NAME = "build-ledger.md"
PLAN_ADOPTED_COLUMN = "plan_adopted_per_round"
PLAN_ADOPTED_NOT_RECORDED = "not-recorded"
# Labelled counts `r1=6 r2=2 r3=0`: sequential rN from 1, non-negative ints.
_PLAN_ADOPTED_TOKEN_RE = re.compile(r"^r([1-9]\d*)=(\d+)$")

PLAN_ONLY_ENV = "DRAIN_PLAN_ONLY"


def ensure_merge_driver(root: Path) -> bool:
    """Install the ledger merge driver in this clone's config; True if written."""
    settings = (
        (f"merge.{MERGE_DRIVER_NAME}.driver", MERGE_DRIVER_COMMAND),
        (f"merge.{MERGE_DRIVER_NAME}.name", MERGE_DRIVER_DESCRIPTION),
    )
    missing_or_wrong = _merge_driver_settings_to_repair(root, settings)
    if not missing_or_wrong:
        return False

    with _merge_driver_config_lock(root):
        missing_or_wrong = _merge_driver_settings_to_repair(root, settings)
        for name, value in missing_or_wrong:
            result = _git_for_ledger(
                root, "config", "--local", "--replace-all", name, value
            )
            if result.returncode != 0:
                raise LedgerError(
                    f"could not install merge driver {name}: {_git_failure_detail(result)}"
                )
        return bool(missing_or_wrong)


def _merge_driver_settings_to_repair(
    root: Path, settings: tuple[tuple[str, str], ...]
) -> list[tuple[str, str]]:
    """Return merge-driver settings that do not have exactly one expected value."""
    missing_or_wrong: list[tuple[str, str]] = []
    for name, value in settings:
        result = _git_for_ledger(root, "config", "--local", "--get-all", name)
        if result.returncode == 1 and not result.stdout and not result.stderr:
            current_values: list[str] = []
        elif result.returncode == 0:
            current_values = result.stdout.splitlines()
        else:
            raise LedgerError(
                f"could not inspect merge driver {name}: "
                f"{_git_failure_detail(result)}"
            )
        if current_values != [value]:
            missing_or_wrong.append((name, value))
    return missing_or_wrong


@contextmanager
def _merge_driver_config_lock(root: Path) -> Iterator[None]:
    """Serialize merge-driver config repair across worktrees and processes.

    The lock lives in Git's common directory, which is shared by linked worktrees.
    Like the ledger flock, its inode remains on disk so waiters always lock the
    same file.
    """
    common_dir = _git_common_directory(
        root, "could not locate the shared Git directory for merge-driver config"
    )
    lock = common_dir / MERGE_DRIVER_CONFIG_LOCK_NAME
    try:
        acquired, waited = acquire_ledger_lock(
            lock, MERGE_DRIVER_CONFIG_LOCK_WAIT_SECONDS
        )
    except LedgerError as exc:
        raise LedgerError(
            f"could not acquire merge-driver config lock {lock}: {exc}"
        ) from exc
    if not acquired:
        raise LedgerError(
            f"could not acquire merge-driver config lock {lock} "
            f"(waited {waited:.2f}s)"
        )

    try:
        yield
    finally:
        release_ledger_lock(lock)


def _split_markdown_row(line: str) -> list[str]:
    """Split one pipe table row into stripped cells."""
    stripped = line.strip()
    if stripped.startswith("|"):
        stripped = stripped[1:]
    if stripped.endswith("|"):
        stripped = stripped[:-1]
    return [cell.strip() for cell in stripped.split("|")]


def _is_table_separator(cells: list[str]) -> bool:
    return bool(cells) and all(re.fullmatch(r":?-{3,}:?", cell) for cell in cells)


def _plan_adopted_cell_ok(cell: str) -> bool:
    """True for ``not-recorded`` or sequential labelled counts ``r1=6 r2=2 r3=0``."""
    if cell == PLAN_ADOPTED_NOT_RECORDED:
        return True
    parts = cell.split(" ")
    if not parts or parts == [""]:
        return False
    for index, part in enumerate(parts, start=1):
        match = _PLAN_ADOPTED_TOKEN_RE.fullmatch(part)
        if match is None or int(match.group(1)) != index:
            return False
    return True


def validate_plan_adopted_column(path: Path) -> list[str]:
    """D6: well-formed ``plan_adopted_per_round`` cells, only when a header names it.

    A missing file, or a table whose header row does not name the column, is
    not an error — today's ledgers have no such column. A dangling link or an
    entry that cannot be looked up is not missing and is reported as a
    "could not read" issue. Unfenced tables only:
    a fenced format example must not be validated as data. Blank lines between
    row groups under one header do not end the table; a new header row or a
    non-table line does. A pipe row whose cell count differs from the header
    is malformed (an interior ``|`` in a cell is the usual cause).
    """
    state = _entry_state(path)
    if state == _ENTRY_BROKEN:
        return [f"could not read {path}: it is a dangling link or cannot be looked up"]
    if state == _ENTRY_ABSENT or not path.is_file():
        return []
    try:
        text = path.read_text(encoding="utf-8")
    except _READ_ERRORS as exc:
        return [f"could not read {path}: {exc}"]
    try:
        lines = text.splitlines()
        fence_states = _fence_mask(lines)
    except LedgerError as exc:
        return [f"{path}: {exc}"]

    issues: list[str] = []
    index = 0
    n_lines = len(lines)
    while index < n_lines:
        if fence_states[index] is not FenceState.OUTSIDE or "|" not in lines[index]:
            index += 1
            continue
        cells = _split_markdown_row(lines[index])
        if PLAN_ADOPTED_COLUMN not in cells:
            index += 1
            continue
        column = cells.index(PLAN_ADOPTED_COLUMN)
        header_width = len(cells)
        sep_index = index + 1
        while sep_index < n_lines and not lines[sep_index].strip():
            sep_index += 1
        if (
            sep_index >= n_lines
            or fence_states[sep_index] is not FenceState.OUTSIDE
            or not _is_table_separator(_split_markdown_row(lines[sep_index]))
        ):
            index += 1
            continue
        row_index = sep_index + 1
        while row_index < n_lines:
            if fence_states[row_index] is not FenceState.OUTSIDE:
                break
            row_line = lines[row_index]
            if not row_line.strip():
                row_index += 1
                continue
            if "|" not in row_line:
                break
            row_cells = _split_markdown_row(row_line)
            if _is_table_separator(row_cells):
                row_index += 1
                continue
            if PLAN_ADOPTED_COLUMN in row_cells:
                break
            where = f"{path}:{row_index + 1}"
            if len(row_cells) != header_width:
                issues.append(
                    f"{where}: row has {len(row_cells)} cells, "
                    f"header has {header_width}"
                )
            else:
                cell = row_cells[column]
                if not _plan_adopted_cell_ok(cell):
                    issues.append(
                        f"{where}: {PLAN_ADOPTED_COLUMN} cell {cell!r} is not "
                        "well-formed — expected 'r1=6 r2=2 r3=0' (labelled "
                        f"counts) or '{PLAN_ADOPTED_NOT_RECORDED}'"
                    )
            row_index += 1
        index = row_index
    return issues


def _print_json(payload: object) -> int:
    """Write one complete JSON value to stdout. Returns 0 for ``return`` sites."""
    print(json.dumps(payload, ensure_ascii=False))
    return 0


def _json_requested(args: argparse.Namespace) -> bool:
    """True when ``--json`` was set. Direct callers may omit the attribute."""
    return bool(getattr(args, "json", False))


def _install_merge_driver(root: Path) -> bool:
    """Install this clone's merge driver, unless the run may only plan; True if written."""
    return os.environ.get(PLAN_ONLY_ENV) != "1" and ensure_merge_driver(root)


def _check_pair(
    ledger: LedgerSnapshot, decisions: LedgerSnapshot, build_ledger: Path | None
) -> str:
    """List every problem of a ledger pair and name its files. Empty when it is clean.

    Only ``build_ledger`` is read from disk. It is None for a pair that is not in a
    checkout, such as the one in HEAD.
    """
    findings, problems, vocabulary = ledger.parsed
    issues = validate(findings, problems, vocabulary)
    issues += _impact_class_issues(findings)
    if _strict_reporting_enabled():
        for finding in findings:
            issues += _impact_admission_issues(
                finding, f"{finding.id} (line {finding.line})"
            )
    issues += _metadata_issues(ledger)
    # The sibling decisions ledger may be absent only while no local decision is
    # cited. When present, its ids and metadata are load-bearing for this file.
    decision_issues = _decision_structure_issues(decisions)
    decision_issues += _metadata_issues(decisions)
    decision_issues += _citation_resolution(ledger, decisions, metadata_reported=True)[1]
    by_file = [(ledger.path, issues), (decisions.path, decision_issues)]
    if build_ledger is not None:
        by_file.append((build_ledger, validate_plan_adopted_column(build_ledger)))
    found = [issue for _path, file_issues in by_file for issue in file_issues]
    if not found:
        return ""
    # Name only the files the reader has to open.
    where = ", ".join(str(path) for path, file_issues in by_file if file_issues)
    return "\n".join(
        [*(f"FAIL {issue}" for issue in found), "", f"{len(found)} problem(s) in {where}"]
    )


def cmd_check(ctx: CommandContext, args: argparse.Namespace) -> int:
    if _install_merge_driver(ctx.workspace.root):
        print(f"installed git merge driver {MERGE_DRIVER_NAME}", file=sys.stderr)
    ledger = _read_snapshot(ctx, args.ledger)
    problems = _check_pair(
        ledger,
        _read_optional_snapshot(ctx, args.decisions),
        args.ledger.parent / BUILD_LEDGER_NAME,
    )
    if problems:
        print(problems, file=sys.stderr)
        return 1
    buckets = summary_buckets(ledger.parsed[0])
    print(
        f"ok: {buckets.total} findings, {len(buckets.pickable)} pickable, "
        f"{buckets.blocked} blocked"
    )
    return 0


# ==== src/findings/ledger.py: Validate candidate ledger pairs and the state of the ledgers in HEAD.

def _validate_snapshot(ledger: LedgerSnapshot) -> list[str]:
    """Validate one ledger alone, without the citations between the two."""
    metadata_issues = _metadata_issues(ledger)
    if "**Area vocabulary:**" not in ledger.text.split("### ", 1)[0]:
        return metadata_issues + _decision_structure_issues(ledger)
    try:
        findings, problems, vocabulary = ledger.parsed
    except LedgerError as exc:
        return [*metadata_issues, str(exc)]
    return (
        metadata_issues
        + validate(findings, problems, vocabulary)
        + _impact_class_issues(findings)
    )


def _validate_text(candidate: str, path: Path) -> list[str]:
    """Validate the text a writer is about to put at ``path``."""
    return _validate_snapshot(LedgerSnapshot(path, candidate))


def _entry_candidate_text(entry: str, ledger: LedgerSnapshot) -> str:
    """Put one standalone entry under the ledger's real vocabulary header."""
    prefix: list[str] = []
    for line, fence_state in zip(ledger.lines, ledger.fence_states, strict=True):
        if fence_state is FenceState.OUTSIDE and line.startswith(ENTRY_MARKER):
            break
        prefix.append(line)
    return "\n".join(prefix) + "\n\n## filed entry\n\n" + entry


def _stamp_filing_entry(entry: str) -> str:
    session_id = os.environ.get("DRAIN_SESSION_ID")
    if not session_id:
        return entry
    lines = entry.splitlines()
    try:
        fence_states = _fence_mask(lines)
    except LedgerError:
        # Attribution precedes validation, including an interrupted fence. A
        # virtual closing delimiter lets us inspect the prefix without repairing
        # the staged text or treating quoted headers as its own header.
        longest_run = max(
            (len(m[0]) for m in re.finditer(r"`+|~+", entry)), default=2
        )
        for character in ("`", "~"):
            try:
                fence_states = _fence_mask([*lines, character * (longest_run + 1)])[:-1]
                break
            except LedgerError:
                continue
        else:
            return entry
    unfenced = "\n".join(
        line for line, state in zip(lines, fence_states, strict=True)
        if state is FenceState.OUTSIDE
    )
    if FILED_FROM_RE.search(unfenced) is None:
        output = os.environ.get("DRAIN_CODEX_OUTPUT")
        filed_from = f"* **Filed from:** {session_id}"
        if output:
            filed_from += f" · output {output}"
        header_index = next(
            (
                index
                for index, (line, state) in enumerate(
                    zip(lines, fence_states, strict=True)
                )
                if state is FenceState.OUTSIDE and HEADER_RE.match(line)
            ),
            None,
        )
        if header_index is not None:
            lines.insert(header_index + 1, filed_from)
            entry = "\n".join(lines) + ("\n" if entry.endswith("\n") else "")
    return entry


def _read_and_validate_entry(
    ctx: CommandContext,
    entry_path: Path, ledger: Path
) -> tuple[str | None, list[str]]:
    """Read and stamp an external path for `cmd_file_status`, then validate its entry.

    Stamping precedes validation so the filing identity matches publication.
    """
    try:
        entry = entry_path.read_text(encoding="utf-8")
        entry = _stamp_filing_entry(entry)
        return _validate_entry_text(entry, _read_snapshot(ctx, ledger), entry_path)
    except LedgerReadRefused:
        raise
    except _READ_ERRORS_LEDGER as exc:
        return None, [f"could not read or parse {entry_path}: {exc}"]


def _read_snapshot_for_entry(ctx: CommandContext, ledger: Path, entry_path: Path) -> LedgerSnapshot:
    """Read the ledger an entry is validated against, naming the entry on failure."""
    try:
        return _read_snapshot(ctx, ledger)
    except (OSError, UnicodeError) as exc:
        raise LedgerError(f"could not read or parse {entry_path}: {exc}") from exc


def _validate_entry_text(
    entry: str, ledger: LedgerSnapshot, entry_path: Path
) -> tuple[str | None, list[str]]:
    """Validate staged text without attributing it to the sweeper."""
    try:
        findings, problems, vocabulary = parse(
            ledger.path, text=_entry_candidate_text(entry, ledger)
        )
    except LedgerError as exc:
        return None, [f"could not read or parse {entry_path}: {exc}"]

    issues = validate(findings, problems, vocabulary, allow_pending=True)
    issues += _impact_class_issues(findings)
    if not findings:
        issues.append(f"{entry_path} has no readable `###` finding entry")
    elif len(findings) != 1:
        issues.append(
            f"{entry_path} must contain exactly one `###` finding entry; "
            f"found {len(findings)}"
        )
    elif findings[0].id != PENDING_ID:
        issues.append(
            f"{entry_path} must carry **ID:** {PENDING_ID}; the merge allocates "
            "the real finding id"
        )
    if len(findings) == 1:
        issues += _impact_admission_issues(findings[0], entry_path)
        issues += _repeated_field_issues(findings[0], entry_path)
        body = _unfenced_body(findings[0])
        if findings[0].entry == "build" and not OPEN_QUESTION_RE.search(body):
            issues.append(OPEN_QUESTION_REFUSAL.format(where=entry_path))
        marker = _answer_evidence_marker(body)
        if marker is not None:
            issues.append(
                f"{entry_path} carries answer evidence; only the answer route may "
                "write **Decision made:**"
            )
    return entry, issues


@dataclass(frozen=True)
class HeadSnapshot:
    """The two ledgers of one commit and their validation result."""

    # None when HEAD does not hold that ledger.
    findings: LedgerSnapshot | None
    decisions: LedgerSnapshot | None
    valid: bool
    detail: str


def _head_ledger_snapshot(
    root: Path, findings: Path, decisions: Path, *, strict_decisions: bool = True
) -> HeadSnapshot:
    """Read and validate the findings and decisions ledgers in HEAD."""
    root = root.resolve()
    commit = _resolve_head(root)
    relative_findings, relative_decisions = (
        _repo_relative(_resolved_repo_path(path), root) for path in (findings, decisions)
    )

    def listed(relative: str) -> bool:
        result = _git_for_ledger(
            root, "ls-tree", "-r", "--name-only", commit, "--", relative
        )
        if result.returncode != 0:
            raise LedgerError(
                f"could not inspect HEAD for {relative}: {_git_failure_detail(result)}"
            )
        return relative in result.stdout.splitlines()

    def read(relative: str, *, strict: bool) -> LedgerSnapshot | None:
        shown = _git_for_ledger(root, "show", f"{commit}:{relative}")
        if shown.returncode == 0:
            return LedgerSnapshot(Path(f"HEAD:{relative}"), shown.stdout)
        if strict:
            raise LedgerError(
                f"could not read {commit}:{relative}: {_git_failure_detail(shown)}"
            )
        return None

    has_findings, has_decisions = listed(relative_findings), listed(relative_decisions)
    head_findings = read(relative_findings, strict=True) if has_findings else None
    head_decisions = (
        read(relative_decisions, strict=strict_decisions) if has_decisions else None
    )
    if head_findings is None:
        return HeadSnapshot(None, head_decisions, False, "findings ledger is not in HEAD")
    if is_controller_export(head_findings.text):
        valid, detail = False, f"{head_findings.path} is a Controller-generated export"
    else:
        valid, detail = _validate_pair(
            root,
            head_findings,
            # Like in the working tree, an absent decisions ledger counts as empty.
            head_decisions or LedgerSnapshot(Path(f"HEAD:{relative_decisions}"), ""),
            None,
        )
    return HeadSnapshot(head_findings, head_decisions, valid, detail)


def _valid_head_findings(root: Path, findings: Path, decisions: Path) -> LedgerSnapshot:
    """Return the findings ledger in HEAD, or refuse a HEAD that cannot be built on."""
    snapshot = _head_ledger_snapshot(root, findings, decisions)
    if snapshot.findings is None:
        raise LedgerError(f"{findings} is not in HEAD; commit it first")
    if not snapshot.valid:
        raise LedgerError(
            f"HEAD does not validate: {snapshot.detail}; repair and commit the "
            "ledgers first"
        )
    return snapshot.findings


# Digests of ledger pairs found clean in this process. One filing validates the same text
# several times: HEAD against the working pair, then the merged candidate against the
# written and the committed ledger.
_CLEAN_LEDGER_PAIRS: set[tuple[str, str]] = set()


def _validate_pair(
    root: Path, ledger: LedgerSnapshot, decisions: LedgerSnapshot, build_ledger: Path | None
) -> tuple[bool, str]:
    """Validate a ledger pair as `check` does, and say what is wrong with it.

    Like `check`, this installs the merge driver when the clone lacks it. A pair already found clean is not checked again. Its build ledger is no part of the
    digest, so it is read every time. A Controller export also depends on its manifest
    and is always checked.
    """
    pair = (_sha256_text(ledger.text), _sha256_text(decisions.text))
    if pair in _CLEAN_LEDGER_PAIRS and not (
        build_ledger is not None and validate_plan_adopted_column(build_ledger)
    ):
        return True, ""
    try:
        # A fresh clone's first ledger write gets the driver its next rebase needs,
        # even when nobody ran `check` there.
        _install_merge_driver(root)
        problems = _check_pair(ledger, decisions, build_ledger)
    except (LedgerError, OSError, UnicodeError, ValueError) as exc:
        return False, str(exc)
    if problems:
        return False, problems.replace("\n", "; ")
    if not is_controller_export(ledger.text):
        _CLEAN_LEDGER_PAIRS.add(pair)
    return True, ""


def _validate_ledger_paths(
    ctx: CommandContext, findings: Path, decisions: Path
) -> tuple[bool, str]:
    """Validate the findings and decisions ledgers in the working tree."""
    try:
        ledger = _read_snapshot(ctx, findings)
    except LedgerReadRefused:
        raise
    except (LedgerError, OSError, UnicodeError, ValueError) as exc:
        return False, str(exc)
    return _validate_candidate_pair(ctx, ledger, decisions)


def _validate_candidate_pair(
    ctx: CommandContext,
    candidate: LedgerSnapshot, decisions: Path
) -> tuple[bool, str]:
    """Validate a findings ledger against the decisions ledger in the working tree."""
    try:
        decision_ledger = _read_optional_snapshot(ctx, decisions)
    except LedgerReadRefused:
        raise
    except (LedgerError, OSError, UnicodeError, ValueError) as exc:
        return False, str(exc)
    return _validate_pair(
        ctx.workspace.root, candidate, decision_ledger, candidate.path.parent / BUILD_LEDGER_NAME
    )


def _candidate_citation_issues(
    ctx: CommandContext,
    decisions: Path, *candidates: LedgerSnapshot
) -> list[list[str]]:
    """Return each candidate's citation issues, against one reading of the decisions.

    A decisions ledger that cannot be read is the same issue for every candidate. A caller
    that reports only what a change introduces is therefore not blocked by it; `check` is
    what reports it.
    """
    try:
        decision_ledger = _read_optional_snapshot(ctx, decisions)
    except LedgerReadRefused:
        raise
    except (LedgerError, OSError, UnicodeError, ValueError) as exc:
        return [[str(exc)] for _candidate in candidates]
    found: list[list[str]] = []
    for candidate in candidates:
        try:
            found.append(_citation_resolution(candidate, decision_ledger)[1])
        except LedgerError as exc:
            found.append([str(exc)])
    return found


def _deferred_preconditions(ctx: CommandContext, ledger: Path, decisions: Path) -> None:
    """Refuse every non-ordinary deferred claim state before mutation."""
    root = ctx.workspace.root.resolve()
    findings = _resolved_repo_path(ledger)
    decisions = _resolved_repo_path(decisions)
    try:
        _resolve_head(root)
    except LedgerError as exc:
        probe = _git_for_ledger(root, "rev-parse", "--verify", "-q", "HEAD^{commit}")
        if probe.returncode == 1:
            raise LedgerError(
                "the findings ledger is tracked but HEAD does not resolve; commit it first"
            ) from exc
        raise

    if not decisions.is_relative_to(root):
        raise LedgerError(
            f"{decisions} must be a tracked file inside the repository, or absent and "
            "untracked, while claims are finalised after the commit; commit, restore "
            "or move it"
        )
    relative_decisions = _repo_relative(decisions, root)
    tracked = _git_for_ledger(
        root, "ls-files", "--error-unmatch", "--", relative_decisions
    )
    if tracked.returncode == 0:
        if not decisions.exists():
            raise LedgerError(
                f"{decisions} must be a tracked file inside the repository, or absent "
                "and untracked, while claims are finalised after the commit; commit, "
                "restore or move it"
            )
    elif tracked.returncode == 1:
        if decisions.exists():
            raise LedgerError(
                f"{decisions} must be a tracked file inside the repository, or absent "
                "and untracked, while claims are finalised after the commit; commit, "
                "restore or move it"
            )
    else:
        raise LedgerError(f"fatal tracked-file probe: {_git_failure_detail(tracked)}")

    _valid_head_findings(ctx.workspace.root, findings, decisions)

    valid, detail = _validate_ledger_paths(ctx, findings, decisions)
    if not valid:
        raise LedgerError(
            f"the working ledgers do not validate: {detail}; repair them first"
        )


def _ledger_bytes_postcondition(
    findings_bytes: bytes | None, decisions_bytes: bytes | None
) -> Callable[[LedgerSnapshot, LedgerSnapshot | None], bool]:
    def holds(findings: LedgerSnapshot, decisions: LedgerSnapshot | None) -> bool:
        return all(
            expected is None
            or (ledger is not None and ledger.text.encode("utf-8") == expected)
            for ledger, expected in (
                (findings, findings_bytes),
                (decisions, decisions_bytes),
            )
        )

    return holds


def _args_decisions(args: argparse.Namespace) -> Path:
    """Return the decisions ledger a command names, defaulting beside the findings ledger.

    Direct in-process callers pass namespaces without ``decisions``; the parser always sets it.
    """
    ledger = _canonical_ledger_path(args.ledger)
    decisions = getattr(args, "decisions", None)
    target = decisions if decisions is not None else ledger.parent / "decisions.md"
    return _canonical_ledger_path(target)


def _written_ledger_suffix(path: Path) -> str:
    """Name the written ledger for callers receiving strict reporting."""
    return f" in {os.path.abspath(path)}" if _strict_reporting_enabled() else ""


# ==== src/findings/effects.py: Conditions a ledger write must satisfy, and the parsed effect of answers.

def _finding_expectation(finding: Finding) -> FindingExpectation:
    return FindingExpectation(
        identifier=finding.id,
        status=finding.status,
        area=finding.area,
        root=finding.root,
        entry=finding.entry,
        blocked=finding.blocked,
        title=finding.title,
        body=tuple(finding.body),
        body_fenced=tuple(finding.body_fenced),
        governed_by=frozenset(finding.governed_by),
    )


def _decision_expectation(decision: Decision) -> DecisionExpectation:
    return DecisionExpectation(
        identifier=decision.id,
        question=decision.question,
        governs=frozenset(decision.governs),
        superseded_by=decision.superseded_by,
        body=tuple(decision.body),
        body_fenced=tuple(decision.body_fenced),
    )


def _ordered_content_preserved(
    expected: tuple[object, ...], actual: tuple[object, ...]
) -> bool:
    """Accept insertions while requiring every captured item in its original order."""
    remaining = iter(actual)
    return all(any(item == candidate for candidate in remaining) for item in expected)


def _finding_matches_expectation(
    finding: Finding, expected: FindingExpectation
) -> bool:
    return (
        finding.status == expected.status
        and finding.root == expected.root
        and finding.entry == expected.entry
        and finding.blocked == expected.blocked
        and _finding_identity_preserved(expected, finding)
        and frozenset(finding.governed_by) == expected.governed_by
    )


def _finding_identity_preserved(
    expected: FindingExpectation, finding: Finding
) -> bool:
    """Match the immutable identity of a claimed finding entry."""
    return (
        finding.title == expected.title
        and finding.area == expected.area
        and _ordered_content_preserved(
            tuple(zip(expected.body, expected.body_fenced, strict=True)),
            tuple(zip(finding.body, finding.body_fenced, strict=True)),
        )
    )


def _findings_preserved(
    expected: Collection[FindingExpectation], findings: Collection[Finding]
) -> bool:
    actual = {finding.id: finding for finding in findings}
    return all(
        (finding := actual.get(item.identifier)) is not None
        and _finding_matches_expectation(finding, item)
        for item in expected
    )


def _decision_matches_expectation(
    decision: Decision, expected: DecisionExpectation
) -> bool:
    return (
        decision.question == expected.question
        and frozenset(decision.governs) == expected.governs
        and decision.superseded_by == expected.superseded_by
        and _ordered_content_preserved(
            tuple(zip(expected.body, expected.body_fenced, strict=True)),
            tuple(zip(decision.body, decision.body_fenced, strict=True)),
        )
    )


def _ledger_snapshot_valid(ledger: LedgerSnapshot, ledger_kind: str) -> bool:
    """Structural and receipt validation for one standalone ledger."""
    issues = _metadata_issues(ledger)
    if ledger_kind == "findings":
        issues += validate(*ledger.parsed)
    else:
        issues += _decision_structure_issues(ledger)
    return not issues


def _ledger_snapshot_preserved(before: Path, after: Path, ledger_kind: str) -> bool:
    """Whether every parsed entry in ``before`` survives semantically in ``after``.

    This is deliberately pure: it reads and parses the two paths but performs no Git
    operation, lock acquisition, recovery, or write.

    The drain supervisor imports this symbol by name across the kit-to-consumer
    vendoring boundary. Its name and ``(before, after, ledger_kind) -> bool``
    signature are part of that contract; changing either requires updating
    ``LedgerOps._snapshot_preserved`` and its capability probe together.
    """
    if ledger_kind not in {"findings", "decisions"}:
        raise ValueError("ledger_kind must be exactly 'findings' or 'decisions'")
    try:
        old = _path_snapshot(before)
        if not _ledger_snapshot_valid(old, ledger_kind):
            return False
        new = _path_snapshot(after)
        if not _ledger_snapshot_valid(new, ledger_kind):
            return False
        if ledger_kind == "findings":
            captured = [_finding_expectation(item) for item in old.parsed[0]]
            return _findings_preserved(captured, new.parsed[0])
        captured_decisions = [_decision_expectation(item) for item in old.decisions]
        actual = {item.id: item for item in new.decisions}
        return all(
            (decision := actual.get(item.identifier)) is not None
            and _decision_matches_expectation(decision, item)
            for item in captured_decisions
        )
    except LedgerReadRefused:
        raise
    except (LedgerError, OSError, UnicodeError):
        return False


def _ledger_entry_ids_preserved(
    before: LedgerSnapshot, after: LedgerSnapshot, ledger_kind: str
) -> bool:
    """Whether all entry IDs in the merge base still exist in the result.

    This intentionally permits in-place edits to existing entries, such as a
    finding status change or a decision's supersession trailer update.
    """
    if ledger_kind not in {"findings", "decisions"}:
        raise ValueError("ledger_kind must be exactly 'findings' or 'decisions'")
    if ledger_kind == "findings":
        before_ids = {finding.id for finding in before.parsed[0]}
        after_ids = {finding.id for finding in after.parsed[0]}
    else:
        before_ids = {decision.id for decision in before.decisions}
        after_ids = {decision.id for decision in after.decisions}
    return before_ids <= after_ids


def _finding_entries_postcondition(
    expected: Collection[FindingExpectation],
) -> Callable[[LedgerSnapshot, LedgerSnapshot | None], bool]:
    def holds(ledger: LedgerSnapshot, _decisions: LedgerSnapshot | None) -> bool:
        findings, problems, vocabulary = ledger.parsed
        return not validate(findings, problems, vocabulary) and _findings_preserved(
            expected, findings
        )

    return holds


def _finding_header_postcondition(
    identifier: str, expected: dict[str, str]
) -> Callable[[LedgerSnapshot, LedgerSnapshot | None], bool]:
    def holds(ledger: LedgerSnapshot, _decisions: LedgerSnapshot | None) -> bool:
        findings, problems, vocabulary = ledger.parsed
        if validate(findings, problems, vocabulary):
            return False
        target = next((finding for finding in findings if finding.id == identifier), None)
        return target is not None and all(
            getattr(target, field) == value for field, value in expected.items()
        )

    return holds


def _receipt_postcondition(
    *, command: str, operation: str, results: Collection[str], decisions: bool
) -> Callable[[LedgerSnapshot, LedgerSnapshot | None], bool]:
    expected_results = list(results)

    def holds(
        findings_ledger: LedgerSnapshot, decisions_ledger: LedgerSnapshot | None
    ) -> bool:
        ledger = decisions_ledger if decisions else findings_ledger
        return ledger is not None and not _metadata_issues(ledger) and any(
            meta.data.get("kind") == MUTATION_RECEIPT_KIND
            and meta.data.get("command") == command
            and meta.data.get("operation") == operation
            and meta.data.get("results") == expected_results
            for meta in ledger.metadata_scan[0]
        )

    return holds


def _decision_trailer_postcondition(
    identifier: str, references: Collection[str]
) -> Callable[[LedgerSnapshot, LedgerSnapshot | None], bool]:
    expected = ", ".join(references)

    def holds(_findings: LedgerSnapshot, ledger: LedgerSnapshot | None) -> bool:
        decisions = ledger.decisions if ledger is not None else []
        target = next((decision for decision in decisions if decision.id == identifier), None)
        return target is not None and target.superseded_by == expected

    return holds


def _contiguous_occurrences(haystack: Collection[str], needle: tuple[str, ...]) -> int:
    values = tuple(haystack)
    if not needle:
        return 0
    return sum(
        values[index : index + len(needle)] == needle
        for index in range(len(values) - len(needle) + 1)
    )


def _answers_postcondition(
    expected: dict[str, AnswerExpectation],
) -> Callable[[LedgerSnapshot, LedgerSnapshot | None], bool]:
    def holds(findings: LedgerSnapshot, _decisions: LedgerSnapshot | None) -> bool:
        ledger = _answer_ledger(findings.text, expected)
        for identifier, answer in expected.items():
            record = {
                "id": identifier,
                "status": answer.status,
                "blocked": answer.blocked,
                "evidence": list(answer.evidence),
                "previous_occurrences": answer.previous_occurrences,
                "previous_line_occurrences": answer.previous_line_occurrences,
                "kind": answer.kind,
            }
            if _answer_effect_state(ledger, record) != "complete":
                return False
        return True

    return holds


@dataclass(frozen=True)
class AnswerLedger:
    """One ledger text parsed once for every answer effect judged against it."""

    lines: list[str]
    fence_states: list[FenceState]
    targets: dict[str, tuple[int, int, re.Match[str]]]


def _answer_ledger(text: str, ids: Collection[str]) -> AnswerLedger:
    """Parse ``text`` once and locate the entries of every answered id.

    A batch judges each answer against the same text; parsing per answer made a
    batch of A answers cost A full ledger scans.
    """
    lines = text.splitlines()
    fence_states = _fence_mask(lines)
    return AnswerLedger(
        lines, fence_states, _answer_target_spans(lines, fence_states, ids)
    )


def _answer_effect_state(
    ledger: AnswerLedger, record: dict[str, object]
) -> Literal["complete", "untouched", "stale", "inconsistent", "missing"]:
    """Classify one recorded answer effect in a parsed ledger."""
    identifier = cast(str, record["id"])
    lines = ledger.lines
    fence_states = ledger.fence_states
    target = ledger.targets.get(identifier)
    if target is None:
        return "missing"
    header_index, end, header_match = target
    status = cast(str, record["status"])
    blocked = cast(str, record["blocked"])
    current_status = header_match.group("status")
    current_blocked = header_match.group("blocked")
    header_done = current_blocked == BLOCKER_NONE and current_status == status
    header_untouched = current_blocked == blocked and current_status == status

    evidence = tuple(cast(list[str], record["evidence"]))
    previous_occurrences = cast(int, record["previous_occurrences"])
    previous_lines = cast(dict[str, int], record["previous_line_occurrences"])
    body = tuple(
        lines[index]
        for index in range(header_index + 1, end)
        if fence_states[index] is FenceState.OUTSIDE
    )
    block_count = _contiguous_occurrences(body, evidence)
    line_counts: dict[str, int] = {}
    for line in body:
        line_counts[line] = line_counts.get(line, 0) + 1
    evidence_line_counts: dict[str, int] = {}
    for line in evidence:
        evidence_line_counts[line] = evidence_line_counts.get(line, 0) + 1
    lines_done = all(
        line_counts.get(line, 0) == previous_lines[line] + count
        for line, count in evidence_line_counts.items()
    )
    lines_untouched = all(
        line_counts.get(line, 0) == previous_lines[line]
        for line in evidence_line_counts
    )
    evidence_done = (
        block_count == previous_occurrences + 1 and lines_done
    )
    evidence_untouched = block_count == previous_occurrences and lines_untouched
    if header_done and evidence_done:
        return "complete"
    if header_untouched and evidence_untouched:
        return "untouched"
    if evidence_untouched and not header_untouched and current_blocked != BLOCKER_NONE:
        # The writer changes header and evidence in one replace, so untouched
        # evidence means this answer never landed, and a header parked on
        # another blocker or status means the entry was re-parked underneath the
        # claim. An unblocked header without the evidence is a partial effect
        # instead, and so is the writer's decision line re-marked `-` or `+` by
        # hand: both stay inconsistent for manual repair.
        decision_evidence = {
            line[2:]
            for line in evidence
            if line.startswith("* ") and DECIDED_MARKER in line
        }
        if not any(
            line.startswith(("- ", "+ ")) and line[2:] in decision_evidence
            for line in body
        ):
            return "stale"
    return "inconsistent"


def _decision_bullet(
    answer: str, fence_states: list[FenceState] | None = None
) -> list[str] | None:
    """The whole `**Decision made:**` bullet, continuation lines included.

    Deliberately not a regex capture. `.*` stops at the first newline, and the
    answering skill writes Felix's reasoning as a wrapped bullet — so a one-line
    capture keeps the letter he chose and silently drops the sentence saying
    *why*, which is the half a later session needs when the decision is
    questioned again. The spool file is unlinked immediately afterwards, so that
    loss is permanent and invisible: validation passes and the run reports
    success.
    """
    lines = answer.splitlines()
    if fence_states is None:
        fence_states = _fence_mask(lines)
    bullets = _decision_bullets(lines, fence_states)
    return bullets[0] if bullets else None


def _decision_bullets(
    lines: list[str],
    fence_states: list[FenceState],
    start: int = 0,
    end: int | None = None,
) -> list[list[str]]:
    """Reconstruct every unfenced decision bullet, including wrapped lines."""
    if end is None:
        end = len(lines)
    bullets: list[list[str]] = []
    index = start
    while index < end:
        if (
            fence_states[index] is not FenceState.OUTSIDE
            or (match := DECISION_BULLET_RE.match(lines[index])) is None
        ):
            index += 1
            continue
        bullet = ["* " + match.group("decision").rstrip()]
        continuation = index + 1
        while continuation < end:
            line = lines[continuation]
            if (
                fence_states[continuation] is not FenceState.OUTSIDE
                or not line.strip()
                or not line[:1].isspace()
            ):
                break
            bullet.append(line.rstrip())
            continuation += 1
        bullets.append(bullet)
        index = continuation
    return bullets


def _parse_answer_contents(
    answer: str, answer_lines: list[str], answer_fence_states: list[FenceState]
) -> tuple[str, list[str]] | None:
    """Parse one answer's contents into its id and complete decision payload."""
    ids = [
        match.group("id")
        for line, fence_state in zip(answer_lines, answer_fence_states, strict=True)
        if fence_state is FenceState.OUTSIDE
        and (match := ANSWER_ID_RE.match(line)) is not None
    ]
    decision_matches = [
        match
        for line, fence_state in zip(answer_lines, answer_fence_states, strict=True)
        if fence_state is FenceState.OUTSIDE
        and (match := DECISION_BULLET_RE.match(line)) is not None
    ]
    bullet = _decision_bullet(answer, answer_fence_states)
    if len(ids) != 1 or bullet is None or len(decision_matches) != 1:
        return None
    return ids[0], bullet


def _parse_answer_file(path: Path) -> tuple[str, list[str]] | None:
    """Parse one claimed answer into its id and complete decision payload."""
    answer = path.read_text(encoding="utf-8")
    answer_lines = answer.splitlines()
    answer_fence_states = _fence_mask(answer_lines)
    return _parse_answer_contents(answer, answer_lines, answer_fence_states)


# ==== src/findings/mutation.py: Locked ledger mutations with idempotent receipts.

# A request id has one required first character plus up to 127 more.
REQUEST_ID_MAX_LENGTH = 128
REQUEST_ID_RE = re.compile(
    rf"^[A-Za-z0-9][A-Za-z0-9._-]{{0,{REQUEST_ID_MAX_LENGTH - 1}}}$"
)


@contextmanager
def _ledger_mutation_scope(ctx: CommandContext, path: Path) -> Iterator[str]:
    """Own one ledger lock and translate its read/write failures consistently."""
    with ExitStack() as scope:
        if ctx.intent is not None and os.environ.get(LEDGER_COMMIT_ENV) != "0":
            scope.enter_context(_id_allocation_fence(ctx, path))
        with _ledger_mutation_scope_clone_locked(ctx, path) as text:
            yield text


@contextmanager
def _ledger_mutation_scope_clone_locked(ctx: CommandContext, path: Path) -> Iterator[str]:
    path = _canonical_ledger_path(path)
    lock = ledger_lock_path(path)
    try:
        acquired, waited_seconds = _acquire_command_lock(ctx, lock)
    except OSError as exc:
        raise LedgerError(f"could not acquire ledger lock {lock}: {exc}") from exc
    if not acquired:
        raise LedgerError(
            f"ledger lock {lock}: another ledger writer still holds it after "
            f"{waited_seconds:.2f}s of retries"
        )
    try:
        _sweep_scratch(path.parent, lambda target: target == path.name)
        text = _read_ledger_text(ctx, path)
        _refuse_controller_export(path, text, "a ledger mutation")
        yield text
    except LedgerError:
        raise
    except OSError as exc:
        raise LedgerError(f"could not mutate ledger {path}: {exc}") from exc
    except UnicodeError as exc:
        raise LedgerError(f"could not read ledger {path}: {exc}") from exc
    finally:
        _release_command_lock(ctx, lock)


def _write_validated(ctx: CommandContext, path: Path, original: str, candidate: str) -> None:
    """Replace the ledger read as ``original``, unless the result would be invalid."""
    issues = _validate_text(candidate, path)
    if issues:
        raise LedgerError(
            "the mutation would leave the ledger invalid:\n"
            + "\n".join(issues)
        )
    _write_if_unchanged(ctx, path, original, candidate)


def _locked_ledger_mutation(ctx: CommandContext, path: Path, build: Callable[[str], str]) -> None:
    """Run one validated, compare-and-swap mutation under the ledger lock."""
    path = _canonical_ledger_path(path)
    with _ledger_mutation_scope(ctx, path) as original:
        _write_validated(ctx, path, original, build(original))


@dataclass(frozen=True)
class MutationRequest:
    command: str
    target: str
    input_sha256: str
    options: dict[str, object]
    request_id_sha256: str | None
    operation: str


def _mutation_request(
    command: str,
    target: str,
    raw_input: bytes,
    section: str | None,
    request_id: str | None,
    *,
    header_changes: dict[str, str] | None = None,
) -> MutationRequest:
    if request_id is not None and REQUEST_ID_RE.fullmatch(request_id) is None:
        raise LedgerError(
            "--request-id must match [A-Za-z0-9][A-Za-z0-9._-]"
            f"{{0,{REQUEST_ID_MAX_LENGTH - 1}}}"
        )
    input_sha256 = _sha256_bytes(raw_input)
    request_hash = _sha256_text(request_id) if request_id is not None else None
    options: dict[str, object] = {"section": section}
    if header_changes is not None:
        options["headers"] = header_changes
    operation = _mutation_operation({
        "command": command, "target": target, "input_sha256": input_sha256,
        "options": options, "request_id_sha256": request_hash,
    })
    return MutationRequest(
        command,
        target,
        input_sha256,
        options,
        request_hash,
        operation,
    )


def _receipt_for(
    request: MutationRequest, results: list[str], effect: list[str]
) -> dict[str, object]:
    return {
        "v": LEDGER_META_VERSION,
        "kind": MUTATION_RECEIPT_KIND,
        "command": request.command,
        "operation": request.operation,
        "request_id_sha256": request.request_id_sha256,
        "target": request.target,
        "input_sha256": request.input_sha256,
        "options": request.options,
        "results": results,
        "effect_lines": len(effect),
        "effect_sha256": _sha256_text("\n".join(effect)),
    }


def _receipt_matches_request(data: dict[str, object], request: MutationRequest) -> bool:
    return (
        data.get("command") == request.command
        and data.get("target") == request.target
        and data.get("input_sha256") == request.input_sha256
        and data.get("options") == request.options
        and data.get("request_id_sha256") == request.request_id_sha256
    )


def _refresh_receipt_effects(
    lines: list[str], metadata: list[LedgerMeta], changed: set[int],
    *, shifted: Callable[[int], int] = lambda index: index,
) -> None:
    """Refresh covering effects in file order, including nested metadata."""
    for meta in metadata:
        if meta.data.get("kind") != MUTATION_RECEIPT_KIND:
            continue
        receipt_index = shifted(meta.line - 1)
        effect_start = shifted(meta.line - 1 - cast(int, meta.data["effect_lines"]))
        if not any(effect_start <= line < receipt_index for line in changed):
            continue
        data = json.loads(lines[receipt_index][len(LEDGER_META_PREFIX):-len(LEDGER_META_SUFFIX)])
        data["effect_lines"] = receipt_index - effect_start
        data["effect_sha256"] = _sha256_text("\n".join(lines[effect_start:receipt_index]))
        lines[receipt_index] = _metadata_line(data)
        changed.add(receipt_index)


def _close_receipt_updates(
    original: str,
    finding_id: str,
    header_line: str,
    path: Path,
    *,
    close_receipts: Collection[LedgerMeta] | None = None,
) -> dict[int, str]:
    """Keep note/header receipts coupled when a later locked write changes a header."""
    match = HEADER_RE.match(header_line)
    if match is None or match.group("id") != finding_id:
        raise LedgerError(f"could not refresh close receipts for {finding_id}")
    metadata = (
        _validated_mutation_metadata(original, path)
        if close_receipts is None
        else close_receipts
    )
    updates: dict[int, str] = {}
    for meta in metadata:
        if (
            meta.data.get("kind") != MUTATION_RECEIPT_KIND
            or meta.data.get("command") not in {"close", "set-header"}
            or meta.data.get("target") != finding_id
        ):
            continue
        refreshed = _receipt_with_header(meta.data, header_line)
        updates[meta.line - 1] = _metadata_line(refreshed)
    return updates


def _receipt_with_header(data: dict[str, object], header_line: str) -> dict[str, object]:
    match = HEADER_RE.match(header_line)
    if match is None:
        raise LedgerError("could not refresh receipt header")
    return {**data, "header_sha256": _sha256_text(header_line), "header_status": match.group("status")}


def _place_receipt(candidate: str, receipt_line: str) -> str:
    """Replace the single unfenced receipt anchor and leave quoted examples intact."""
    lines = candidate.splitlines()
    mask = _fence_mask(lines)
    anchors = [
        index
        for index, line in enumerate(lines)
        if mask[index] is FenceState.OUTSIDE and line == RECEIPT_PLACEHOLDER
    ]
    if len(anchors) != 1:
        raise LedgerError("receipt-bearing mutation misplaced its receipt anchor")
    lines[anchors[0]] = receipt_line
    return chr(10).join(lines) + (chr(10) if candidate.endswith(chr(10)) else "")


def _validated_mutation_metadata(text: str, path: Path) -> list[LedgerMeta]:
    """Refuse corrupt receipts before an append, replay, or trailer rewrite."""
    ledger = LedgerSnapshot(path, text)
    issues = _metadata_issues(ledger)
    if issues:
        raise LedgerError("the ledger contains invalid metadata:\n" + "\n".join(issues))
    return ledger.metadata_scan[0]


def _locked_receipted_mutation(
    ctx: CommandContext,
    path: Path,
    request: MutationRequest,
    build: Callable[
        [str],
        tuple[str, list[str], list[str]]
        | tuple[str, list[str], list[str], dict[str, object]],
    ],
) -> list[str]:
    """Run or replay one receipt-bearing ledger mutation under its lock."""
    path = _canonical_ledger_path(path)
    with _ledger_mutation_scope(ctx, path) as original:
        metadata = _validated_mutation_metadata(original, path)
        matching = [
            meta
            for meta in metadata
            if meta.data.get("kind") == MUTATION_RECEIPT_KIND
            and meta.data.get("command") == request.command
            and meta.data.get("operation") == request.operation
        ]
        if matching:
            receipt = matching[0].data
            if not _receipt_matches_request(receipt, request):
                raise LedgerError(
                    "--request-id was already used for different input, target, "
                    "or options in this ledger command"
                )
            _fsync_directory(path.parent)
            return list(cast(list[str], receipt["results"]))
        built = build(original)
        if len(built) == 3:
            candidate, results, effect = built
            receipt_fields: dict[str, object] = {}
        else:
            candidate, results, effect, receipt_fields = built
        if not effect:
            raise LedgerError("receipt-bearing mutation produced an empty effect")
        receipt = _receipt_for(request, results, effect)
        receipt.update(receipt_fields)
        receipt_line = _metadata_line(receipt)
        candidate = _place_receipt(candidate, receipt_line)
        issues = _validate_text(candidate, path)
        if issues:
            raise LedgerError(
                "the mutation would leave the ledger invalid:\n" + "\n".join(issues)
            )
        _write_if_unchanged(
            ctx, path, original, candidate, durable_directory=True
        )
        return results


def _locate_finding_header(text: str, identifier: str) -> tuple[list[str], int]:
    """Return the lines and header index for one real finding id."""
    lines, headers, _ = _unfenced_header_matches(text)
    target = next(
        (
            (header_index, match)
            for _heading_index, header_index, match in headers
            if match.group("id") == identifier
        ),
        None,
    )
    if target is None:
        raise LedgerError(f"finding id {identifier} is not present in the ledger")
    return lines, target[0]


# ==== src/findings/mergedriver.py: The git merge driver for the two append-only ledgers.

def _pure_insertions(base: list[str], side: list[str]) -> dict[int, list[str]] | None:
    """Decompose ``side`` into ``base`` plus inserted blocks keyed by base index.

    Greedy leftmost matching: ``base`` is a subsequence of ``side`` exactly when
    every base line is found, so ``None`` means the side deleted or rewrote a
    line and is not a pure append. An inserted line equal to the next base
    line is matched as that base line and shifts its block by one; the block
    stays contiguous either way, which is the property the receipts need.
    """
    blocks: dict[int, list[str]] = {}
    cursor = 0
    for index, line in enumerate(base):
        start = cursor
        while cursor < len(side) and side[cursor] != line:
            cursor += 1
        if cursor == len(side):
            return None
        if cursor > start:
            blocks[index] = side[start:cursor]
        cursor += 1
    if cursor < len(side):
        blocks[len(base)] = side[cursor:]
    return blocks


def merge_ledger_blocks(
    base: str, ours: str, theirs: str, *, preserve_line_endings: bool = False
) -> str | None:
    """Merge independent base-relative edits, keeping insertion blocks whole.

    Git's own ``merge=union`` refines a conflict against the two sides' common
    lines, so two receipted effects that begin with the same line were folded
    into one and the second receipt lost its effect line (measured
    2026-09-12, f-20260907-04). Here every inserted block is emitted whole, ours
    before theirs at the same base index, and an identical block on both sides
    is emitted once. Pure insertions retain their original greedy alignment.
    Other edits use line ranges in the base. Identical replacements appear once,
    incompatible overlapping replacements and insertions inside a replaced range
    return ``None`` for git's ordinary text merge. Boundary insertions survive.
    Carry retains exact line endings so published receipt bytes stay unchanged.
    """
    base_lines = base.splitlines(keepends=preserve_line_endings)

    def edits(side: str) -> list[tuple[int, int, list[str]]]:
        lines = side.splitlines(keepends=preserve_line_endings)
        blocks = _pure_insertions(base_lines, lines)
        if blocks is not None:
            return [(index, index, block) for index, block in blocks.items()]
        return [
            (start, end, lines[side_start:side_end])
            for tag, start, end, side_start, side_end in difflib.SequenceMatcher(
                None, base_lines, lines, autojunk=False
            ).get_opcodes()
            if tag != "equal"
        ]

    ours_edits, theirs_edits = edits(ours), edits(theirs)
    for start, end, block in ours_edits:
        for other_start, other_end, other_block in theirs_edits:
            if (start, end, block) == (other_start, other_end, other_block):
                continue
            if (max(start, other_start) < min(end, other_end)
                    or start < other_start < end
                    or other_start < start < other_end):
                return None

    # Sorting puts insertions before replacements at their shared start. Python's
    # stable order retains ours-before-theirs for distinct insertion blocks.
    combined = sorted(ours_edits + [edit for edit in theirs_edits if edit not in ours_edits],
                      key=lambda edit: (edit[0], edit[1]))
    merged: list[str] = []
    cursor = 0
    for start, end, block in combined:
        merged.extend(base_lines[cursor:start])
        merged.extend(block)
        cursor = end
    merged.extend(base_lines[cursor:])
    if preserve_line_endings:
        return "".join(merged)
    return "\n".join(merged) + "\n" if merged else ""


def _carry_published_insertions(
    root: Path, base: str, ours: str, theirs: str, path: Path, upstream: str
) -> str:
    """Remove only inserted receipt windows witnessed in frozen upstream history."""
    if re.fullmatch(r"[0-9a-f]{40,64}", upstream) is None:
        raise LedgerError("carry upstream must be a frozen commit SHA")

    def validated(text: str) -> list[LedgerMeta]:
        ledger = LedgerSnapshot(path, text)
        issues = _validate_snapshot(ledger)
        if issues or is_controller_export(text):
            raise LedgerError("carry ledger does not validate: " + "\n".join(issues))
        return ledger.metadata_scan[0]

    base_metadata = validated(base)
    validated(ours)
    source_metadata = validated(theirs)
    base_keys = {
        (meta.data.get("command"), meta.data.get("operation"))
        for meta in base_metadata
    }
    lines = theirs.splitlines(keepends=True)
    inserted: set[int] = set()
    for tag, _start, _end, start, end in difflib.SequenceMatcher(
        None, base.splitlines(keepends=True), lines, autojunk=False
    ).get_opcodes():
        if tag == "insert":
            inserted.update(range(start, end))
    candidates = [
        meta
        for meta in source_metadata
        if meta.data.get("kind") == MUTATION_RECEIPT_KIND
        and (meta.data["command"], meta.data["operation"]) not in base_keys
        and all(
            index in inserted
            for index in range(
                meta.line - 1 - cast(int, meta.data["effect_lines"]), meta.line
            )
        )
    ]
    if not candidates:
        return theirs

    # Read only the relevant ledger, and only for commits narrowed by an exact
    # receipt-line pickaxe. Multiple batch/effect candidates share this cache.
    snapshots: dict[str, tuple[list[str], list[LedgerMeta]]] = {}
    relative = path.relative_to(root).as_posix()

    def snapshot(commit: str) -> tuple[list[str], list[LedgerMeta]]:
        if commit not in snapshots:
            result = _git_for_ledger_bytes(root, "show", f"{commit}:{relative}")
            if result.returncode:
                detail = os.fsdecode(result.stderr).strip()
                raise LedgerError("could not read carry publication witness: " + detail)
            text = result.stdout.decode("utf-8")
            snapshots[commit] = (text.splitlines(keepends=True), validated(text))
        return snapshots[commit]

    def witnessed(
        source: LedgerMeta, witness_lines: list[str], metadata: list[LedgerMeta]
    ) -> bool:
        start = source.line - 1 - cast(int, source.data["effect_lines"])
        window = lines[start:source.line]
        return any(
            item.data == source.data
            and witness_lines[
                item.line - 1 - cast(int, item.data["effect_lines"]):item.line
            ] == window
            for item in metadata
            if item.data.get("kind") == MUTATION_RECEIPT_KIND
        )

    upstream_lines, upstream_metadata = snapshot(upstream)
    suppressed: set[int] = set()
    for meta in candidates:
        data = meta.data
        current = [
            item for item in upstream_metadata
            if item.data.get("kind") == MUTATION_RECEIPT_KIND
            and item.data["command"] == data["command"]
            and item.data["operation"] == data["operation"]
        ]
        if not current:
            continue
        request = MutationRequest(
            str(data["command"]), str(data["target"]), str(data["input_sha256"]),
            cast(dict[str, object], data["options"]),
            cast(str | None, data["request_id_sha256"]), str(data["operation"]),
        )
        if (len(current) != 1
                or not _receipt_matches_request(current[0].data, request)
                or current[0].data["results"] != data["results"]):
            raise LedgerError("carry publication receipt has different request or results")
        start = meta.line - 1 - cast(int, data["effect_lines"])

        proven = witnessed(meta, upstream_lines, upstream_metadata)
        if not proven:
            history = _git_for_ledger(
                root, "log", "--format=%H", "--full-history", "-m",
                "-S" + lines[meta.line - 1].rstrip("\r\n"), upstream,
                "--", relative,
            )
            if history.returncode:
                raise LedgerError(
                    "could not inspect carry publication history: "
                    + _git_failure_detail(history)
                )
            for commit in dict.fromkeys(history.stdout.splitlines()):
                try:
                    witness_lines, metadata = snapshot(commit)
                except LedgerError:
                    continue
                if witnessed(meta, witness_lines, metadata):
                    proven = True
                    break
        if not proven:
            raise LedgerError("carry insertion has no exact publication witness")
        suppressed.update(range(start, meta.line))
    return "".join(line for index, line in enumerate(lines) if index not in suppressed)


def cmd_merge_driver(ctx: CommandContext, args: argparse.Namespace) -> int:
    """Git merge driver entry: ``%O %A %B %P``, result written into ``%A``.

    A non-zero exit tells git the file conflicts and leaves ``%A`` as written,
    so ordinary refusals hand the three inputs to ``git merge-file`` -- the
    merge git would have done without a driver -- and validate a clean ledger
    result too, so an invalid union never reports success. Opted-in carry proof
    failures refuse directly, before a textual fallback can hide invalid inputs.
    """
    root = ctx.workspace.root
    ledger_kind = MERGE_DRIVER_LEDGERS.get(Path(args.path).as_posix())
    reason: str
    controller_export = False
    if ledger_kind is None:
        reason = f"{args.path} is not a ledger this driver merges"
    else:
        try:
            sides = []
            for side in (args.base, args.ours, args.theirs):
                # Publication witnesses compare exact effect and receipt bytes.
                # Ordinary callers retain universal-newline reads.
                with side.open(
                    encoding="utf-8",
                    newline="" if getattr(args, "carry_upstream", None) else None,
                ) as stream:
                    sides.append(stream.read())
        except (OSError, UnicodeDecodeError) as exc:
            merged = None
            reason = f"could not read the merge inputs: {exc}"
        else:
            controller_export = any(is_controller_export(side) for side in sides)
            if controller_export:
                # A block append after the JSON fence is invisible to the
                # export parser, so it would validate and then be discarded at
                # the Controller's next regeneration.
                merged = None
                reason = "a side is a Controller-generated export"
            else:
                if getattr(args, "carry_upstream", None):
                    try:
                        sides[2] = _carry_published_insertions(
                            root, *sides, root / args.path, args.carry_upstream
                        )
                    except (LedgerError, OSError, UnicodeError) as exc:
                        # A fallback could hide corrupt source proof behind a
                        # clean textual merge, so carry proof failures refuse.
                        print(
                            f"merge-driver: carry publication proof refused: {exc}",
                            file=sys.stderr,
                        )
                        return 1
                    merged = merge_ledger_blocks(*sides, preserve_line_endings=True)
                else:
                    merged = merge_ledger_blocks(*sides)
                reason = "the sides contain incompatible overlapping edits"
        if merged is not None:
            try:
                candidate = LedgerSnapshot(root / args.path, merged)
                valid = _ledger_snapshot_valid(candidate, ledger_kind)
                preserved = valid and _ledger_entry_ids_preserved(
                    _read_snapshot(ctx, args.base), candidate, ledger_kind
                )
            except LedgerReadRefused:
                raise
            except (LedgerError, OSError, UnicodeError) as exc:
                valid = False
                reason = f"the merged blocks could not be validated: {exc}"
            else:
                reason = "the merged blocks do not validate together"
            if valid and not preserved:
                reason = "the merged blocks removed entries from the merge base"
            if valid and preserved:
                args.ours.write_text(merged, encoding="utf-8")
                return 0
    print(
        f"merge-driver: {reason}; {args.path} is left to git merge-file",
        file=sys.stderr,
    )
    result = _git_for_ledger(
        root,
        "merge-file",
        "-L", "ours", "-L", "base", "-L", "theirs",
        str(args.ours), str(args.base), str(args.theirs),
    )
    if result.stderr.strip():
        for line in result.stderr.splitlines():
            print(f"merge-driver: git merge-file: {line}", file=sys.stderr)
    if controller_export:
        # Validation cannot vouch for this result: a markdown tail after the
        # JSON fence is invisible to the export parser. The file is resolved by
        # regenerating it from the Controller, never by a clean driver merge.
        print(
            f"merge-driver: {args.path} is a Controller-generated export; left "
            "conflicted — regenerate it from the Controller",
            file=sys.stderr,
        )
        return 1
    if result.returncode == 0:
        if ledger_kind is not None:
            try:
                result_ledger = _read_snapshot(ctx, args.ours)
                valid = _ledger_snapshot_valid(result_ledger, ledger_kind)
                preserved = valid and _ledger_entry_ids_preserved(
                    _read_snapshot(ctx, args.base), result_ledger, ledger_kind
                )
            except LedgerReadRefused:
                raise
            except (LedgerError, OSError, UnicodeError) as exc:
                print(
                    f"merge-driver: could not validate git merge-file result for "
                    f"{args.path} ({args.ours}): {exc}",
                    file=sys.stderr,
                )
                valid = False
                preserved = False
            if not valid:
                print(
                    f"merge-driver: git merge-file joined {args.path} cleanly but "
                    "the result does not validate; left conflicted for a hand",
                    file=sys.stderr,
                )
                return 1
            if not preserved:
                print(
                    f"merge-driver: git merge-file removed entries from the merge "
                    f"base for {args.path}; left conflicted for a hand",
                    file=sys.stderr,
                )
                return 1
        return 0
    return result.returncode if 0 < result.returncode < 128 else 1


# ==== src/findings/commit.py: Commit an exact ledger snapshot through a private index and the hooks.

LEDGER_COMMIT_COMMANDS = frozenset(
    {
        "file",
        "merge-inbox",
        "apply-answers",
        "set-header",
        "annotate",
        "close",
        "record-decision",
        "set-trailer",
    }
)
INDEX_LOCK_WAIT_SECONDS = 300.0
INDEX_LOCK_POLL_SECONDS = 0.1

LEDGER_HOOK_TIMEOUT_SECONDS = 600.0
LEDGER_HOOK_TERM_GRACE_SECONDS = 30.0
LEDGER_INDEX_FILE_MODE = 0o600

LEDGER_INDEX_NAME_PREFIX = "findings-ledger-index-"
ANSWERS_COMMIT_FAILED = "ledger applied, commit failed"


def _save_ledger_commit_scratch(
    root: Path,
    intent: LedgerCommitIntent,
    *,
    path: Path | None = None,
    content: bytes | None = None,
    suffix: str = "",
) -> Path | None:
    """Save ledger bytes outside the checkout; never gate the commit."""
    path = path or intent.ledger
    content = intent.written_bytes if content is None else content
    try:
        directory = Path(tempfile.gettempdir()).resolve()
        root = root.resolve()
        if directory == root or root in directory.parents:
            directory = Path("/tmp")
        fd, name = tempfile.mkstemp(
            prefix=f"findings-ledger-{intent.command}-",
            suffix=f"-{suffix}{path.name}",
            dir=directory,
        )
    except (OSError, UnicodeError):
        return None
    scratch = Path(name)
    try:
        with os.fdopen(fd, "wb") as handle:
            handle.write(content or b"")
            handle.flush()
            os.fsync(handle.fileno())
    except OSError:
        # A partial copy would be named as the recovery bytes; drop it.
        _discard_scratch(scratch)
        return None
    return scratch


def _discard_scratch(path: Path | None) -> None:
    if path is not None:
        with suppress(OSError):
            path.unlink()


def _create_temporary_git_index(root: Path) -> Path:
    """Reserve a private index path without sharing scratch-file allocation."""
    directory = Path(tempfile.gettempdir()).resolve()
    root = root.resolve()
    if directory == root or root in directory.parents:
        directory = Path("/tmp")
    for _attempt in range(PUBLISH_NAME_ATTEMPTS):
        candidate = directory / f"{LEDGER_INDEX_NAME_PREFIX}{_unique_suffix()}"
        try:
            descriptor = os.open(
                candidate,
                os.O_CREAT | os.O_EXCL | os.O_WRONLY,
                LEDGER_INDEX_FILE_MODE,
            )
        except FileExistsError:
            continue
        try:
            os.close(descriptor)
            candidate.unlink()
        except OSError:
            with suppress(OSError):
                os.close(descriptor)
            with suppress(OSError):
                candidate.unlink()
            raise
        return candidate
    raise OSError(f"could not reserve a unique temporary index path in {directory}")


def _head_postcondition(root: Path, intent: LedgerCommitIntent) -> tuple[bool, str]:
    """Validate HEAD and prove this command's semantic postcondition there."""
    try:
        snapshot = _head_ledger_snapshot(
            root, intent.findings, intent.decisions, strict_decisions=False
        )
        if snapshot.findings is None:
            return False, "the findings ledger is not in HEAD"
        if not snapshot.valid:
            return False, f"HEAD ledger validation failed: {snapshot.detail}"
        if intent.postcondition is None:
            return False, "no semantic postcondition was registered"
        if not intent.postcondition(snapshot.findings, snapshot.decisions):
            return False, "the command's write is not in HEAD"
        return True, ""
    except LedgerReadRefused:
        raise
    except (LedgerError, OSError, UnicodeError, ValueError) as exc:
        return False, f"could not verify HEAD: {exc}"


def _finalize_claims_command(ctx: CommandContext, intent: LedgerCommitIntent, claim: Path) -> str:
    """The command that releases this write's claim once the write is in HEAD."""
    spool = _resolved_repo_path(claim.parent / claim.name.removesuffix(".claim"))
    answers = intent.command == "apply-answers"
    inbox = _resolved_repo_path(ctx.workspace.inbox) if answers else spool
    return (
        f"{Path(__file__).resolve()} --ledger {_resolved_repo_path(intent.ledger)} "
        f"--decisions {_resolved_repo_path(intent.decisions)} finalize-claims "
        f"--inbox {inbox}" + (f" --answers {spool}" if answers else "")
    )


def _warn_ledger_commit(
    ctx: CommandContext,
    intent: LedgerCommitIntent,
    cause: str,
    scratch: Path | None,
    companion_scratch: Path | None = None,
    *,
    durable_head: str = "",
) -> None:
    identifiers = " ".join(intent.identifiers) or "(unknown ids)"
    recovery = f"; written bytes: {scratch}" if scratch is not None else ""
    if companion_scratch is not None:
        recovery += f"; companion bytes: {companion_scratch}"
    if intent.claim is not None:
        if intent.command == "apply-answers":
            recovery += (
                f"; the claim at {intent.claim} keeps the answers for the next "
                "apply-answers or finalize-claims"
            )
        else:
            recovery += (
                f"; the claim at {intent.claim} keeps the batch for the next merge-inbox "
                "or finalize-claims"
            )
        recovery += f"; run {_finalize_claims_command(ctx, intent, intent.claim)}"
    if intent.provisional:
        recovery += (
            "; the id(s) "
            + " ".join(intent.provisional)
            + " printed above are provisional — a replay re-mints any that were used meanwhile"
        )
    if _ledger_guard_refusal(cause):
        prefix = (
            f"WARNING ledger commit for {intent.ledger} after {intent.command} "
            f"({identifiers}) was not committed: the ledger rollback guard refused it "
            "(the bytes drop committed content, or preservation could not be established): "
        )
        recovery += ". " + _rollback_remedy(intent.ledger)
    elif durable_head:
        prefix = (
            f"WARNING ledger commit for {intent.ledger} after {intent.command} "
            f"({identifiers}) is durable as {durable_head} but was not fully verified: "
        )
    else:
        prefix = (
            f"WARNING ledger commit for {intent.ledger} after {intent.command} "
            f"({identifiers}) did not preserve the write in HEAD: "
        )
    print(prefix + f"{cause}{recovery}", file=sys.stderr)


def _run_ledger_hook(
    root: Path, environment: dict[str, str]
) -> tuple[bool, bool, str]:
    """Run the repository pre-commit hook on the private index."""
    git = shutil.which("git") or "/usr/bin/git"
    process = subprocess.Popen(
        [git, "hook", "run", "--ignore-missing", "pre-commit"],
        cwd=root,
        env=environment,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        start_new_session=True,
    )
    term_sent = False
    kill_sent = False
    stdout = ""
    stderr = ""

    def stream_text(value: object) -> str:
        if isinstance(value, bytes):
            return value.decode("utf-8", errors="replace")
        return value if isinstance(value, str) else ""

    def group_alive() -> bool:
        try:
            os.killpg(process.pid, 0)
        except ProcessLookupError:
            return False
        except OSError:
            # Permission errors and an indeterminate group state fail closed:
            # never assume a descendant is gone before releasing the ledger lock.
            return True
        return True

    def terminate_group() -> None:
        nonlocal term_sent
        if term_sent:
            return
        term_sent = True
        with suppress(OSError):
            os.killpg(process.pid, signal.SIGTERM)

    def remember_partial(exc: subprocess.TimeoutExpired) -> None:
        nonlocal stdout, stderr
        partial_stdout = getattr(exc, "output", None)
        partial_stderr = getattr(exc, "stderr", None)
        if partial_stdout is not None:
            stdout = stream_text(partial_stdout)
        if partial_stderr is not None:
            stderr = stream_text(partial_stderr)

    def wait_for_group_grace() -> None:
        """Wait until the group exits or the full TERM grace has elapsed."""
        nonlocal stdout, stderr
        deadline = time.monotonic() + LEDGER_HOOK_TERM_GRACE_SECONDS
        while group_alive():
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                break
            try:
                stdout, stderr = process.communicate(
                    timeout=min(remaining, LEDGER_LOCK_RETRY_INTERVAL_SECONDS)
                )
            except subprocess.TimeoutExpired as exc:
                remember_partial(exc)
            remaining = deadline - time.monotonic()
            if remaining > 0:
                time.sleep(min(LEDGER_LOCK_RETRY_INTERVAL_SECONDS, remaining))
        if not group_alive() and process.poll() is not None:
            stdout, stderr = process.communicate()

    try:
        stdout, stderr = process.communicate(timeout=LEDGER_HOOK_TIMEOUT_SECONDS)
    except subprocess.TimeoutExpired as exc:
        remember_partial(exc)
        terminate_group()
    else:
        if group_alive():
            # The direct hook exited before the normal timeout, but a descendant
            # still owns the session. Give the group the same TERM/grace/KILL
            # treatment before considering the hook complete.
            terminate_group()
    if term_sent:
        # communicate() can return as soon as the direct process exits while a
        # detached descendant still owns the group. The grace is therefore
        # measured from the TERM signal and checked independently of pipes.
        wait_for_group_grace()
        if group_alive():
            kill_sent = True
            with suppress(OSError):
                os.killpg(process.pid, signal.SIGKILL)
            stdout, stderr = process.communicate()
    if term_sent:
        detail = "\n".join(
            part.strip()
            for part in (stream_text(stderr), stream_text(stdout))
            if part.strip()
        )
        if detail:
            sys.stderr.write(detail + "\n")
        return False, kill_sent, (
            "pre-commit hook refused the ledger commit: timeout"
            + (f"; {detail}" if detail else "")
        )
    output = "\n".join(
        part for part in (stream_text(stdout), stream_text(stderr)) if part
    )
    if output:
        sys.stderr.write(output)
        if not output.endswith("\n"):
            sys.stderr.write("\n")
    if process.returncode != 0:
        return False, kill_sent, "pre-commit hook refused the ledger commit"
    return True, kill_sent, ""


def _commit_blob(
    root: Path,
    relative: str,
    scratch: Path | None,
    content: bytes | None,
) -> tuple[str | None, str | None]:
    """Hash one exact ledger byte string into the object store."""
    try:
        saved_bytes = scratch.read_bytes() if scratch is not None else content or b""
    except (OSError, UnicodeError) as exc:
        return None, f"could not read saved bytes for {relative}: {exc}"
    if scratch is not None:
        result = _git_for_ledger(
            root, "hash-object", "-w", "--path", relative, str(scratch)
        )
    else:
        result = _git_for_ledger_env(
            root,
            os.environ.copy(),
            "hash-object",
            "-w",
            "--path",
            relative,
            "--stdin",
            stdin=content or b"",
        )
    if result.returncode != 0:
        return None, _git_failure_detail(result)
    blob = result.stdout.strip()
    if isinstance(blob, bytes):
        blob = blob.decode("ascii", errors="replace")
    if SHA256_RE.fullmatch(blob) is None and not re.fullmatch(r"[0-9a-f]{40,64}", blob):
        return None, "git hash-object returned an invalid object id"
    stored = _git_for_ledger_bytes(root, "cat-file", "blob", blob)
    if stored.returncode != 0:
        detail = (stored.stderr or stored.stdout).decode("utf-8", errors="replace")
        detail = detail.strip().replace("\n", "; ")
        return None, (
            f"{LEDGER_BLOB_READ_FAILURE_CAUSE}:{relative}: "
            f"{detail or f'git exited {stored.returncode} without a diagnostic'}"
        )
    if stored.stdout != saved_bytes:
        return None, (
            f"{LEDGER_BLOB_BYTES_MISMATCH_CAUSE}:{relative}: "
            "stored blob differs from saved bytes"
        )
    return blob, None


def _ledger_superseded_error(
    root: Path, intent: LedgerCommitIntent, current_head: str
) -> LedgerSupersededError | None:
    """Detect a foreign ledger replacement since this command's write."""
    if intent.head_at_write is None or intent.head_at_write == current_head:
        return None
    paths = [intent.ledger]
    if intent.companion is not None:
        paths.append(intent.companion)
    changed: list[str] = []
    for path in paths:
        relative = _repo_relative(_resolved_repo_path(path), root)
        before = _head_file_blob(root, intent.head_at_write, relative)
        after = _head_file_blob(root, current_head, relative)
        if before != after:
            changed.append(relative)
    if not changed:
        return None
    return LedgerSupersededError(
        f"ledger superseded: HEAD moved from {intent.head_at_write} to "
        f"{current_head}; ledger blob changed for {', '.join(changed)}"
    )


def _refresh_ledger_index(
    root: Path, relative_modes_blobs: list[tuple[str, str, str]]
) -> tuple[bool, str]:
    """Refresh only ledger index entries, preserving unrelated staged work."""
    last = "index refresh not attempted"
    wait_seconds = INDEX_LOCK_WAIT_SECONDS
    poll_seconds = INDEX_LOCK_POLL_SECONDS
    configured_index = os.environ.get("GIT_INDEX_FILE")
    if configured_index:
        index_path = Path(configured_index)
        if not index_path.is_absolute():
            index_path = root / index_path
        index_lock = index_path.with_name(index_path.name + ".lock")
    else:
        lock_result = _git_for_ledger(root, "rev-parse", "--git-path", "index.lock")
        index_lock = Path(lock_result.stdout.strip()) if lock_result.returncode == 0 else None
        if index_lock is not None and not index_lock.is_absolute():
            index_lock = root / index_lock
    deadline = time.monotonic() + wait_seconds

    def wait_for_index_lock() -> bool:
        if index_lock is None:
            return True
        while index_lock.exists():
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                return False
            time.sleep(min(poll_seconds, remaining))
        return True

    def lock_timeout() -> tuple[bool, str]:
        lock_name = str(index_lock) if index_lock is not None else "the Git index lock"
        return False, (
            f"timed out after {wait_seconds:.1f}s waiting for "
            f"{lock_name} to disappear"
        )

    if not wait_for_index_lock():
        return lock_timeout()
    while True:
        last_result: subprocess.CompletedProcess[str] | None = None
        for relative, mode, blob in relative_modes_blobs:
            last_result = _git_for_ledger(
                root,
                "update-index",
                "--add",
                "--cacheinfo",
                f"{mode},{blob},{relative}",
            )
            if last_result.returncode != 0:
                break
        if last_result is None or last_result.returncode == 0:
            return True, ""
        last = _git_failure_detail(last_result)
        if "index.lock" not in last and "index.lock" not in (last_result.stderr or ""):
            break
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            return lock_timeout()
        # A peer may acquire the lock after the initial absence check. Give it
        # the same bounded window to finish, then retry the path-scoped update.
        time.sleep(min(poll_seconds, remaining))
        if not wait_for_index_lock():
            return lock_timeout()
    return False, last


class _CommitStopped(Exception):
    """One phase of a ledger commit ended the attempt without a durable result."""

    def __init__(self, cause: str, *, durable_head: str = "") -> None:
        self.durable_head = durable_head
        super().__init__(cause)


@dataclass(frozen=True)
class _CommitFile:
    """One ledger file of a commit, with the exact bytes the command wrote."""

    path: Path
    relative: str
    expected: bytes | None
    saved: Path | None

    def content(self) -> bytes:
        return self.saved.read_bytes() if self.saved is not None else self.expected or b""


@dataclass
class _CommitAttempt:
    """What the phases of one commit attempt share."""

    intent: LedgerCommitIntent
    root: Path
    files: list[_CommitFile] = field(default_factory=list)
    # Set once the branch ref moved: every later failure still names a durable commit.
    installed_head: str = ""


def _index_blob(root: Path, relative: str, head: str) -> str | None:
    """Return the unconflicted index entry's blob for one path."""
    staged = _git_for_ledger(root, "ls-files", "--stage", "--", relative)
    if staged.returncode != 0:
        raise _CommitStopped(
            f"ledger commit is durable but index refresh failed: "
            f"could not inspect index entry for {relative}: "
            f"{_git_failure_detail(staged)}",
            durable_head=head,
        )
    for record in staged.stdout.splitlines():
        metadata, separator, indexed_path = record.partition("\t")
        fields = metadata.split()
        if separator and indexed_path == relative and len(fields) == 3 and fields[2] == "0":
            return fields[1]
    return None


def _repair_durable_index(
    ctx: CommandContext, attempt: _CommitAttempt, head: str
) -> LedgerCommitResult:
    """Report a write HEAD already holds as durable.

    For commit-ledger only, first point a stale index entry back at HEAD when
    the worktree still equals it.
    """
    intent, root = attempt.intent, attempt.root
    durable = LedgerCommitResult(True, durable_head=head)
    if intent.command != "commit-ledger" or not head:
        return durable
    relative = _repo_relative(_resolved_repo_path(intent.ledger), root)
    try:
        blob = _head_file_blob(root, head, relative)
        if blob is None:
            return durable
        head_bytes = _git_for_ledger_bytes(root, "cat-file", "blob", blob)
        if head_bytes.returncode != 0:
            detail = (head_bytes.stderr or head_bytes.stdout).decode(
                "utf-8", errors="replace"
            ).strip().replace("\n", "; ")
            raise _CommitStopped(
                f"ledger commit is durable but index refresh failed: "
                f"could not read HEAD blob for {relative}: "
                f"{detail or f'git exited {head_bytes.returncode} without a diagnostic'}",
                durable_head=head,
            )
        if _read_ledger_bytes(ctx, _resolved_repo_path(intent.ledger)) != head_bytes.stdout:
            return durable
        mode = _head_file_mode(root, head, relative)
        if _index_blob(root, relative, head) == blob:
            return durable
        refreshed, detail = _refresh_ledger_index(root, [(relative, mode, blob)])
    except LedgerReadRefused:
        raise
    except (LedgerError, OSError, UnicodeError, ValueError) as exc:
        raise _CommitStopped(
            f"ledger commit is durable but index refresh failed: {exc}", durable_head=head
        ) from exc
    if not refreshed:
        raise _CommitStopped(
            f"ledger commit is durable but index refresh failed: {detail}", durable_head=head
        )
    return durable


def _prepare_ledger_commit(
    ctx: CommandContext,
    attempt: _CommitAttempt, scratch: Path | None, companion_scratch: Path | None
) -> LedgerCommitResult | None:
    """Collect the files to commit; an untracked ledger has nothing to preserve."""
    intent, root = attempt.intent, attempt.root
    relative = _repo_relative(_resolved_repo_path(intent.ledger), root)
    attempt.files = [_CommitFile(intent.ledger, relative, intent.written_bytes, scratch)]
    if intent.companion is not None:
        attempt.files.append(_CommitFile(
            intent.companion,
            _repo_relative(_resolved_repo_path(intent.companion), root),
            intent.companion_bytes,
            companion_scratch,
        ))
    tracked = _git_for_ledger(root, "ls-files", "--error-unmatch", "--", relative)
    if tracked.returncode == 1:
        try:
            durable_head = _resolve_head(root)
        except LedgerError:
            durable_head = ""
        return _repair_durable_index(ctx, attempt, durable_head)
    if tracked.returncode != 0:
        raise _CommitStopped(f"fatal tracked-file probe: {_git_failure_detail(tracked)}")
    for companion in attempt.files[1:]:
        tracked = _git_for_ledger(root, "ls-files", "--error-unmatch", "--", companion.relative)
        if tracked.returncode == 1:
            raise _CommitStopped(f"companion ledger is untracked: {companion.relative}")
        if tracked.returncode != 0:
            raise _CommitStopped(f"fatal tracked-file probe: {_git_failure_detail(tracked)}")
    dirty = _git_for_ledger(
        root, "diff", "--quiet", "HEAD", "--", *(file.relative for file in attempt.files)
    )
    if dirty.returncode not in {0, 1}:
        raise _CommitStopped(f"fatal HEAD dirtiness probe: {_git_failure_detail(dirty)}")
    return None


def _validate_ledger_commit(
    ctx: CommandContext, attempt: _CommitAttempt, *, require_worktree_match: bool
) -> str:
    """Return the parent commit, once the exact bytes may be committed on it."""
    intent, root = attempt.intent, attempt.root
    for file in attempt.files:
        if file.expected is None and file.saved is None:
            raise _CommitStopped(f"no exact bytes were recorded for {file.path}")
        if require_worktree_match:
            try:
                matches = _read_ledger_bytes(ctx, _resolved_repo_path(file.path)) == file.content()
            except (OSError, UnicodeError) as exc:
                raise _CommitStopped(
                    f"could not read exact ledger bytes for {file.path}: {exc}"
                ) from exc
            if not matches:
                raise _CommitStopped(
                    f"worktree ledger differs from the exact bytes written by {intent.command}"
                )
    if require_worktree_match:
        valid, detail = _validate_ledger_paths(ctx, intent.findings, intent.decisions)
        if not valid:
            raise _CommitStopped(f"ledger validation refused the commit: {detail}")

    current_head = _resolve_head(root)
    old_head = intent.expected_head or current_head
    if intent.expected_head is not None and current_head != intent.expected_head:
        raise _CommitStopped(f"HEAD is {current_head}, not {intent.expected_head}")
    for file in attempt.files:
        try:
            blob = _head_file_blob(root, old_head, file.relative)
            kind = "decisions" if file.path == intent.decisions else "findings"
            _refuse_ledger_rollback(root, file.path, blob, old_head, file.content(), kind)
        except (LedgerError, OSError, UnicodeError) as exc:
            cause = str(exc)
            if not cause.startswith(LEDGER_ROLLBACK_PREFIX):
                cause = f"{LEDGER_ROLLBACK_PREFIX} {file.path}, parent {old_head}: {exc}"
            raise _CommitStopped(cause) from exc
    return old_head


def _head_holds_write(attempt: _CommitAttempt, old_head: str) -> bool:
    """Whether the command's write is already in HEAD, so no commit is needed."""
    intent, root = attempt.intent, attempt.root
    # A no-op consumer mutation has no semantic postcondition to evaluate.
    # If its exact saved bytes already occupy HEAD, that is durable and must
    # not turn into an empty commit merely because the write was observed.
    if intent.postcondition is None:
        for file in attempt.files:
            try:
                content = file.content()
            except (OSError, UnicodeError) as exc:
                raise _CommitStopped(
                    f"could not read exact ledger bytes for {file.relative}: {exc}"
                ) from exc
            shown = _git_for_ledger(root, "show", f"{old_head}:{file.relative}")
            if shown.returncode != 0 or shown.stdout.encode("utf-8") != content:
                break
        else:
            return True

    # The worktree may have returned to its old HEAD bytes after this
    # command's replacement, or may have moved independently while the
    # command's exact bytes are already represented in HEAD. Semantic
    # durability is checked independently of the dirtiness probe: foreign
    # worktree contents never suppress a saved commit, and an effect already
    # proven in HEAD never receives an empty commit.
    holds, _detail = _head_postcondition(attempt.root, intent)
    if holds:
        return True
    superseded = _ledger_superseded_error(root, intent, old_head)
    if superseded is not None:
        raise _CommitStopped(str(superseded))
    return False


def _hook_failure_cause(detail: str, *, killed: bool) -> str:
    """Name the patch a killed hook left the unstaged changes in."""
    if not killed:
        return detail
    stash_match = re.search(
        r"Stashing unstaged files to (?P<path>[^\n]+?)(?:\.\s|\.$|\n|$)", detail
    )
    if stash_match is None:
        return detail
    stash_path = stash_match.group("path").rstrip(".")
    if f"Restored changes from {stash_path}" in detail:
        return detail
    return (
        f"{detail}; unstaged changes left in {stash_path}; restore with: git apply {stash_path}"
    )


def _hooked_ledger_tree(
    attempt: _CommitAttempt, old_head: str
) -> tuple[str, list[tuple[str, str, str]]]:
    """Build the tree with the exact bytes in a private index the hook accepts."""
    try:
        temp_index = _create_temporary_git_index(attempt.root)
    except OSError as exc:
        raise _CommitStopped(f"could not create temporary git index: {exc}") from exc
    try:
        root = attempt.root
        environment = os.environ.copy()
        environment["GIT_INDEX_FILE"] = str(temp_index)
        read_tree = _git_for_ledger_env(root, environment, "read-tree", old_head)
        if read_tree.returncode != 0:
            raise _CommitStopped(f"temporary index read-tree failed: {_git_failure_detail(read_tree)}")
        modes_blobs: list[tuple[str, str, str]] = []
        for file in attempt.files:
            blob, error = _commit_blob(root, file.relative, file.saved, file.expected)
            if blob is None:
                raise _CommitStopped(f"hash-object failed for {file.relative}: {error}")
            mode = _head_file_mode(root, old_head, file.relative)
            update = _git_for_ledger_env(
                root,
                environment,
                "update-index",
                "--add",
                "--cacheinfo",
                f"{mode},{blob},{file.relative}",
            )
            if update.returncode != 0:
                raise _CommitStopped(f"temporary index update failed: {_git_failure_detail(update)}")
            modes_blobs.append((file.relative, mode, blob))
        hooked, killed, hook_detail = _run_ledger_hook(root, environment)
        if not hooked:
            raise _CommitStopped(_hook_failure_cause(hook_detail, killed=killed))
        for relative, _mode, blob in modes_blobs:
            observed = _git_for_ledger_env(root, environment, "rev-parse", f":{relative}")
            if observed.returncode != 0 or observed.stdout.strip() != blob:
                raise _CommitStopped(f"pre-commit hook changed exact ledger bytes for {relative}")
        tree = _git_for_ledger_env(root, environment, "write-tree")
        if tree.returncode != 0:
            raise _CommitStopped(f"temporary index write-tree failed: {_git_failure_detail(tree)}")
        return tree.stdout.strip(), modes_blobs
    finally:
        with suppress(OSError):
            temp_index.unlink()


def _publish_ledger_commit(
    ctx: CommandContext, attempt: _CommitAttempt, old_head: str
) -> LedgerCommitResult:
    """Create the commit, move the branch to it and refresh the real index."""
    intent, root = attempt.intent, attempt.root
    tree, modes_blobs = _hooked_ledger_tree(attempt, old_head)
    signing = _git_for_ledger(root, "config", "--type=bool", "--get", "commit.gpgsign")
    if signing.returncode not in {0, 1}:
        raise _CommitStopped(f"commit.gpgsign read failed: {_git_failure_detail(signing)}")
    signing_args = ["-S"] if signing.stdout.strip() == "true" else []
    commit_environment = dict(os.environ)
    commit_environment["SSH_ASKPASS_REQUIRE"] = "never"
    commit = _git_for_ledger_env(
        root,
        commit_environment,
        "commit-tree",
        tree,
        *signing_args,
        "-p",
        old_head,
        stdin=(intent.subject or "docs(findings): commit the verified ledger bytes") + "\n",
        start_new_session=True,
    )
    if commit.returncode != 0:
        raise _CommitStopped(f"commit-tree failed: {_git_failure_detail(commit)}")
    new_head = commit.stdout.strip()
    head_ref = _git_for_ledger(root, "symbolic-ref", "-q", "HEAD")
    if head_ref.returncode != 0 or not head_ref.stdout.strip():
        raise _CommitStopped("detached HEAD cannot receive an exact ledger commit")
    update_ref = _git_for_ledger(
        root, "update-ref", head_ref.stdout.strip(), new_head, old_head
    )
    if update_ref.returncode != 0:
        holds, _detail = _head_postcondition(attempt.root, intent)
        if holds:
            return _repair_durable_index(ctx, attempt, _resolve_head(root))
        raise _CommitStopped(f"HEAD moved during commit: {_git_failure_detail(update_ref)}")
    attempt.installed_head = new_head
    refreshed, refresh_detail = _refresh_ledger_index(root, modes_blobs)
    if not refreshed:
        raise _CommitStopped(
            f"ledger commit is durable but index refresh failed: {refresh_detail}",
            durable_head=new_head,
        )
    holds, detail = _head_postcondition(attempt.root, intent)
    if not holds:
        raise _CommitStopped(detail, durable_head=new_head)
    return LedgerCommitResult(True, durable_head=new_head, phase="after-update-ref")


def _attempt_ledger_commit(
    ctx: CommandContext,
    intent: LedgerCommitIntent,
    *,
    lock_held: bool = False,
    warn: bool = True,
    require_worktree_match: bool = False,
) -> LedgerCommitResult:
    """Commit exactly the command's bytes through a hooked temporary index."""
    if not intent.replaced or os.environ.get(LEDGER_COMMIT_ENV) == "0":
        return LedgerCommitResult(False)
    for path in (intent.ledger, intent.companion):
        if path is None:
            continue
        root = _clone_id_allocation_root(ctx, path)
        if root is not None and held_ledger_lock_fd(_clone_id_fence_lock(root)) is None:
            raise LedgerError("ledger commit outside the clone-wide id fence")
    _id_allocation_test_point("commit")
    scratch = _save_ledger_commit_scratch(ctx.workspace.root, intent)
    companion_scratch = (
        _save_ledger_commit_scratch(
            ctx.workspace.root,
            intent,
            path=intent.companion,
            content=intent.companion_bytes,
            suffix="companion-",
        )
        if intent.companion is not None
        else None
    )
    attempt = _CommitAttempt(intent, ctx.workspace.root.resolve())
    lock = ledger_lock_path(_resolved_repo_path(intent.ledger))
    acquired_here = False
    try:
        if not lock_held:
            acquired_here, waited = _acquire_command_lock(ctx, lock, LEDGER_LOCK_WAIT_SECONDS)
            if not acquired_here:
                raise _CommitStopped(
                    f"ledger lock {lock}: another ledger writer still holds it after "
                    f"{waited:.2f}s of retries"
                )
        result = _prepare_ledger_commit(ctx, attempt, scratch, companion_scratch)
        if result is None:
            old_head = _validate_ledger_commit(
                ctx, attempt, require_worktree_match=require_worktree_match
            )
            if _head_holds_write(attempt, old_head):
                result = _repair_durable_index(ctx, attempt, old_head)
            else:
                result = _publish_ledger_commit(ctx, attempt, old_head)
    except _CommitStopped as exc:
        cause, durable_head = str(exc), exc.durable_head
    except LedgerReadRefused as exc:
        cause, durable_head = str(exc), attempt.installed_head
    except (LedgerError, OSError, UnicodeError, ValueError) as exc:
        cause, durable_head = f"commit helper failed: {exc}", attempt.installed_head
    else:
        _discard_scratch(scratch)
        _discard_scratch(companion_scratch)
        return result
    finally:
        if acquired_here:
            _release_command_lock(ctx, lock)
    # An unborn repository has no HEAD to preserve yet.  The mutation
    # remains successful and the untracked ledger is intentionally skipped;
    # emitting the normal recovery warning would turn that supported setup
    # into a false durability alarm.
    unborn_head = (intent.head_at_write is None
                   and cause.startswith("commit helper failed: could not resolve HEAD:"))
    if warn and not unborn_head:
        _warn_ledger_commit(
            ctx, intent, cause, scratch, companion_scratch, durable_head=durable_head
        )
    return LedgerCommitResult(
        False, cause, durable_head, "after-update-ref" if durable_head else "before-update-ref"
    )


def _commit_applied_answers(
    ctx: CommandContext, intent: LedgerCommitIntent
) -> tuple[LedgerCommitResult, bool]:
    """Commit answers applied under the held consumer lock; True means exit status 3.

    This mode owns a durability contract, so a failed commit is retried once
    and then reported instead of being left to the next writer.
    """
    first = _attempt_ledger_commit(ctx, intent, warn=False)
    if first.durable or not intent.replaced or os.environ.get(LEDGER_COMMIT_ENV) == "0":
        return first, False
    if first.durable_head:
        _warn_ledger_commit(
            ctx, intent, first.cause, _save_ledger_commit_scratch(ctx.workspace.root, intent),
            durable_head=first.durable_head,
        )
        return first, True
    retry = _attempt_ledger_commit(ctx, intent, warn=False)
    if retry.durable:
        return retry, False
    _warn_ledger_commit(
        ctx,
        intent, retry.cause or first.cause, _save_ledger_commit_scratch(ctx.workspace.root, intent),
        durable_head=retry.durable_head,
    )
    print(ANSWERS_COMMIT_FAILED, file=sys.stderr)
    return first, True


def _print_commit_metadata(result: LedgerCommitResult | None = None,
                           *, phase: str = "before-update-ref", sha: str = "",
                           stream: object | None = None) -> None:
    """State the writer phase and durable head on every commit-ledger exit."""
    if result is not None:
        phase = result.phase
        sha = result.durable_head
    output = sys.stdout if stream is None else stream
    print(f"phase={phase}", file=output)
    if sha:
        print(f"sha={sha}", file=output)


def cmd_commit_ledger(ctx: CommandContext, args: argparse.Namespace) -> int:
    """Commit an expected ledger snapshot while holding the writer lock."""
    try:
        with ExitStack() as scope:
            if os.environ.get(LEDGER_COMMIT_ENV) != "0":
                scope.enter_context(_id_allocation_fence(ctx, args.ledger))
            return _cmd_commit_ledger_clone_locked(ctx, args)
    except LedgerError as exc:
        _print_commit_metadata(phase="before-update-ref")
        print(f"FAIL {exc}", file=sys.stderr)
        return 1


def _cmd_commit_ledger_clone_locked(ctx: CommandContext, args: argparse.Namespace) -> int:
    ledger = _resolved_repo_path(args.ledger)
    expected_path = _resolved_repo_path(args.expected)
    lock = ledger_lock_path(ledger)
    try:
        acquired, waited = _acquire_command_lock(ctx, lock, LEDGER_LOCK_WAIT_SECONDS)
        if not acquired:
            _print_commit_metadata(phase="before-update-ref")
            print(
                f"FAIL ledger lock {lock}: another ledger writer still holds it "
                f"after {waited:.2f}s of retries",
                file=sys.stderr,
            )
            return 1
        try:
            actual_head = _resolve_head(ctx.workspace.root.resolve())
            if actual_head != args.expected_head:
                _print_commit_metadata(phase="before-update-ref")
                print(
                    f"FAIL HEAD is {actual_head}, not --expected-head {args.expected_head}",
                    file=sys.stderr,
                )
                return 1
            expected_bytes = expected_path.read_bytes()
            if _read_ledger_bytes(ctx, ledger) != expected_bytes:
                _print_commit_metadata(phase="before-update-ref")
                print(
                    f"FAIL worktree ledger differs from --expected {expected_path}",
                    file=sys.stderr,
                )
                return 1
            is_decisions = ledger == _resolved_repo_path(args.decisions)
            intent = LedgerCommitIntent(
                command="commit-ledger",
                ledger=ledger,
                findings=_resolved_repo_path(args.ledger),
                decisions=_resolved_repo_path(args.decisions),
                subject=args.subject
                or "docs(findings): commit the verified ledger bytes",
                expected_head=args.expected_head,
                postcondition=_ledger_bytes_postcondition(
                    None if is_decisions else expected_bytes,
                    expected_bytes if is_decisions else None,
                ),
                replaced=True,
                written_bytes=expected_bytes,
            )
            result = _attempt_ledger_commit(
                ctx, intent, lock_held=True, require_worktree_match=True
            )
            if not result.durable:
                _print_commit_metadata(result)
                print(f"FAIL {result.cause or 'ledger commit failed'}", file=sys.stderr)
                return 1
            _print_commit_metadata(result)
            return 0
        finally:
            _release_command_lock(ctx, lock)
    except (LedgerError, OSError, UnicodeError, ValueError) as exc:
        _print_commit_metadata(phase="before-update-ref")
        print(f"FAIL {exc}", file=sys.stderr)
        return 1


# ==== src/findings/claims.py: Claim intents, spool files, quarantine and recovery of an interrupted claim.

MERGE_INTENT_NAME = ".merge-intent.json"


def _load_claim_record(claim: Path) -> dict[str, object]:
    """Read a claim's raw intent record. Raises ``_READ_JSON_ERRORS`` only."""
    record = json.loads(_claim_intent_path(claim).read_text(encoding="utf-8"))
    if not isinstance(record, dict):
        raise ValueError("the claim intent is not an object")
    return record


def _claim_flag(record: Mapping[str, object], name: str) -> bool:
    value = record.get(name, False)
    if not isinstance(value, bool):
        raise ValueError(f"{name} must be a boolean")
    return value


def _claim_id_list(value: object, name: str) -> list[str]:
    if not isinstance(value, list) or not all(
        isinstance(identifier, str) and ID_RE.fullmatch(identifier) is not None
        for identifier in value
    ):
        raise ValueError(f"invalid {name}")
    return list(value)


def _recorded_answer_ids(record: Mapping[str, object]) -> set[str]:
    """Every finding id an answers record names, without judging its effects."""
    raw_ids = record.get("ids", [])
    if not isinstance(raw_ids, list) or not all(
        isinstance(identifier, str) for identifier in raw_ids
    ):
        raise ValueError("invalid ids")
    candidates: list[object] = list(raw_ids)
    for name in ("files", "receipt_ids"):
        members = record.get(name)
        if members is None:
            continue
        if not isinstance(members, dict):
            raise ValueError(f"{name} must be an object")
        candidates += [
            value.get("id") if isinstance(value, dict) else value
            for value in members.values()
        ]
    return {
        identifier
        for identifier in candidates
        if isinstance(identifier, str) and ID_RE.fullmatch(identifier)
    }


def _standing_answers_claim(
    spool: Path,
) -> tuple[Path, set[str], bool]:
    """Read ids and the repair marker from an answers claim without mutating it."""
    claim = spool.with_name(f"{spool.name}.claim")
    if not _entry_exists(claim, directory=True):
        return claim, set(), False
    if not claim.is_dir():
        raise LedgerError(f"answers claim {claim} exists but is not a directory")

    manual_repair = False
    identifiers: set[str] = set()
    if _entry_state(_claim_intent_path(claim)) != _ENTRY_ABSENT:
        try:
            record = _load_claim_record(claim)
            manual_repair = _claim_flag(record, "manual_repair")
            identifiers = _recorded_answer_ids(record)
        except _READ_JSON_ERRORS as exc:
            raise LedgerError(f"could not inspect answers claim {claim}: {exc}") from exc

    for answer_path in sorted(claim.glob("*.md")):
        try:
            lines = answer_path.read_text(encoding="utf-8").splitlines()
        except (OSError, UnicodeError) as exc:
            raise LedgerError(
                f"could not inspect answer file {answer_path}: {exc}"
            ) from exc
        states = _fence_mask(lines)
        identifiers.update(
            match.group("id")
            for line, state in zip(lines, states, strict=True)
            if state is FenceState.OUTSIDE
            and (match := ANSWER_ID_RE.match(line)) is not None
        )

    if not identifiers:
        raise LedgerError(f"answers claim {claim} contains no readable finding ids")
    return claim, identifiers, manual_repair


def _manual_repair_answers_claim_ids(spool: Path) -> tuple[str, ...]:
    """Read the durable manual-repair marker without touching an answers claim."""
    claim = spool.with_name(f"{spool.name}.claim")
    intent_path = _claim_intent_path(claim)
    state = _entry_state(intent_path)
    # A broken intent (_ENTRY_BROKEN) deliberately falls through to the reader,
    # whose "could not read" refusal stops apply-answers with exit 1.
    if state == _ENTRY_ABSENT or (
        state == _ENTRY_PRESENT and not intent_path.is_file()
    ):
        return ()
    try:
        record = _load_claim_record(claim)
        if not _claim_flag(record, "manual_repair"):
            return ()
        return tuple(sorted(set(_claim_id_list(record.get("ids"), "ids"))))
    except _READ_JSON_ERRORS as exc:
        raise LedgerError(f"could not read {intent_path}: {exc}") from exc


def claim_spool(
    ctx: CommandContext,
    spool: Path,
    claim: Path,
    legacy: Path | None = None,
    *,
    into_existing: bool = False,
) -> list[Path] | None:
    """Take exclusive ownership of a spool's published files, by rename.

    Shared by both spool consumers — the inbox of filed findings and the spool of
    answered decisions. They fold different things into the ledger, but the
    dangerous half is identical, so it lives here once.

    The fixed directory records durable ownership of one batch. ``os.mkdir``
    is atomic, so two consumers cannot both claim the same published files; the
    ledger flock provides writer exclusion across different batches and spool
    consumers. Both are needed because the drain applies answers between
    clusters while `/decide` may apply them from another terminal.

    Claiming by RENAME is what makes a refused batch survivable: it sits at a
    fixed inspectable path instead of having been consumed. A writer publishing
    between the glob and the rename simply lands in the next batch.

    Returns the claimed paths (possibly empty), or None when another consumer
    holds the claim.
    """
    # Checked BEFORE the empty-spool shortcut, never after: a refusal moves the
    # batch INTO the claim, so the spool is normally empty afterwards. Testing
    # emptiness first would hide the leftover in exactly the situation it exists
    # to signal.
    if claim.exists() and not into_existing:
        return None

    published = sorted(spool.glob("*.md"))
    if legacy is not None and legacy.exists():
        published.append(legacy)
    if not published:
        return []
    # Every member lands in the claim under its bare name, and that name is how
    # the merge tells the legacy inbox apart (it has no filing date to read).
    # A spool file carrying it would be misdated, or overwritten on rename.
    if legacy is not None and (spool / legacy.name).exists():
        raise LedgerError(
            f"{spool / legacy.name} is named like the legacy inbox {legacy}; "
            "rename it to <YYYYMMDD-HHMMSS>-<suffix>.md by hand, then retry — "
            "nothing was claimed"
        )

    if into_existing:
        for source in published:
            destination = claim / source.name
            if destination.exists():
                raise LedgerError(
                    f"cannot claim {source} into {destination}: the destination "
                    "already exists; the claim and inbox are unchanged"
                )

    if not into_existing:
        try:
            os.mkdir(claim)
        except FileExistsError:
            # Lost the race between the check above and here. That check is only the
            # cheap early report; this is the mutex.
            return None

        try:
            _open_claim_intent(ctx, claim)
        except OSError:
            with suppress(OSError):
                claim.rmdir()
            raise

    claimed: list[Path] = []
    for source in published:
        destination = claim / source.name
        try:
            os.rename(source, destination)
        except FileNotFoundError:
            continue
        _remove_consumed_published_twin(spool, source)
        claimed.append(destination)

    if not claimed and not into_existing:
        # Everything vanished under us between the glob and the rename. Drop the
        # claim rather than leaving an empty one: `claim.exists()` means "a batch
        # is sitting outside the queue", and an empty directory asserting that
        # would refuse every later consume until someone deleted it by hand.
        _remove_claim_intent(ctx, claim)
        claim.rmdir()
    return claimed


def _claim_intent_path(claim: Path) -> Path:
    return claim / MERGE_INTENT_NAME


def _open_claim_intent(ctx: CommandContext, claim: Path) -> None:
    """Record a claim of either kind whose batch nothing has judged yet."""
    _persist_claim_intent(ctx, claim, {"phase": "claimed"}, None)


def _save_claim_intent(
    ctx: CommandContext,
    claim: Path, intent: InboxClaimIntent | AnswersClaimIntent
) -> None:
    """Replace the durable record, and reserve exactly the ids it names."""
    _persist_claim_intent(ctx, claim, intent.payload(), intent.ids)


def _persist_claim_intent(
    ctx: CommandContext,
    claim: Path, payload: Mapping[str, object], ids: Collection[str] | None
) -> None:
    """Reserve new ids before the durable intent, release old ones only after it."""
    if ids is not None:
        _set_claim_id_reservation(ctx.id_reservations, claim, ids, retain_previous=True)
    _atomic_write(
        _claim_intent_path(claim), json.dumps(payload, sort_keys=True),
        durable_directory=True,
    )
    if ids is not None:
        _set_claim_id_reservation(ctx.id_reservations, claim, ids)


def _mark_refused_inbox_claim(ctx: CommandContext, claim: Path) -> None:
    """Record a never-written deferred batch without changing its intent fields."""
    try:
        intent = _read_inbox_claim_intent(claim)
        if intent is None or intent.phase != "prepared":
            return
        # The refused merge may have reserved ids this record does not name yet.
        _persist_claim_intent(ctx, claim, replace(intent, refused=True).payload(), None)
    except (LedgerError, OSError) as exc:
        # Replacement may have succeeded before directory fsync failed.
        print(f"FAIL could not record refusal of {claim}: {exc}", file=sys.stderr)


def _kept_claim_provisional_ids(
    intent: InboxClaimIntent, names: Collection[str]
) -> dict[str, set[str]] | None:
    """Keep cumulative provisional provenance for the surviving filings."""
    if intent.provisional_ids is None:
        return None
    return {
        name: ids for name, ids in intent.provisional_ids.items() if name in names
    }


def _relocate_claim_file_durably(
    claim: Path,
    destination_dir: Path,
    name: str,
    *,
    conflict_message: str,
    missing_message: str,
    on_move: Callable[[], None] | None = None,
) -> None:
    """Move one claimed file and make either side of a replay durable."""
    source = claim / name
    destination = destination_dir / name
    source_exists = source.exists()
    destination_exists = destination.exists()
    if source_exists and destination_exists:
        raise LedgerError(conflict_message)
    if not source_exists and not destination_exists:
        raise LedgerError(missing_message)

    moved = source_exists
    if moved:
        os.rename(source, destination)
        if on_move is not None:
            on_move()
    _fsync_directory(claim)
    _fsync_directory(destination_dir)


def _mark_answers_claim_manual_repair(
    ctx: CommandContext, claim: Path, ids: Collection[str]
) -> None:
    """Durably type an inconsistent prepared answers claim for later readers."""
    intent = _read_answers_claim_intent(claim)
    if intent is None or intent.phase != "prepared" or intent.files is None:
        raise LedgerError(
            f"cannot mark answers claim {claim} for manual repair: "
            "its prepared intent is missing"
        )
    sorted_ids = sorted(set(ids))
    if not sorted_ids or not set(sorted_ids).issubset(intent.ids):
        raise LedgerError(
            f"cannot mark answers claim {claim} for manual repair: "
            "its intent does not record the inconsistent finding ids"
        )
    _save_claim_intent(ctx, claim, replace(intent, manual_repair=True))


def _remove_claim_intent(ctx: CommandContext, claim: Path) -> None:
    _claim_intent_path(claim).unlink(missing_ok=True)
    for scratch in claim.glob(f"{MERGE_INTENT_NAME}.tmp-*"):
        scratch.unlink(missing_ok=True)
    registry = ctx.id_reservations
    if registry is None:
        registry = _git_common_directory(
            ctx.workspace.root, "could not locate the shared Git directory for id reservations"
        ) / CLONE_WIDE_ID_RESERVATIONS_NAME
    reservation = registry / f"{_sha256_text(str(claim.resolve()))}.json"
    try:
        reservation.stat()
    except FileNotFoundError:
        return
    _fsync_directory(claim)
    _set_claim_id_reservation(registry, claim, ())


def _relocate_quarantined_files(
    claim: Path,
    refused: Path,
    quarantined: dict[str, str],
    *,
    directory_kind: str,
    missing_kind: str,
) -> None:
    """Move claimed files into ``refused``.

    A file already at its destination is the completed half of a crashed move
    and is accepted on replay.
    """
    if not quarantined:
        return
    try:
        if not refused.exists():
            refused.mkdir(parents=True)
        elif not refused.is_dir():
            raise LedgerError(
                f"cannot quarantine {directory_kind}: {refused} exists but is not "
                "a directory"
            )
        _fsync_directory(refused.parent)
        for name, reason in sorted(quarantined.items()):
            _relocate_claim_file_durably(
                claim,
                refused,
                name,
                conflict_message=(
                    f"cannot quarantine {name}: destination {refused / name} "
                    "already exists"
                ),
                missing_message=(
                    f"quarantined {missing_kind} {name} is missing from both "
                    f"{claim} and {refused}; the claim is kept"
                ),
                on_move=lambda name=name, reason=reason: print(
                    f"quarantined {name}: {reason}"
                ),
            )
    except LedgerError:
        raise
    except OSError as exc:
        raise LedgerError(
            f"could not quarantine {directory_kind} from {claim} into {refused}: "
            f"{exc}"
        ) from exc


def _quarantine_claim_files(
    ctx: CommandContext,
    claim: Path, spool: Path, intent: AnswersClaimIntent
) -> AnswersClaimIntent:
    """Move quarantined answer files to a durable side directory.

    Quarantine is part of the claim lifecycle. The intent names every file before
    this move, newly discovered unreadable ones included, so a crash leaves a
    restartable record; a file already at its refused destination is the completed
    half of that move and is accepted on replay. Returns the intent of the claim
    without the moved files.
    """
    if intent.unreadable:
        intent = replace(
            intent,
            quarantined={
                **intent.quarantined, **dict.fromkeys(intent.unreadable, "unreadable"),
            },
            unreadable=(),
        )
        _save_claim_intent(ctx, claim, intent)
    _relocate_quarantined_files(
        claim,
        spool.with_name(f"{spool.name}.refused"),
        intent.quarantined,
        directory_kind="answers",
        missing_kind="answer",
    )
    return replace(intent, claimed=tuple(
        path for path in intent.claimed if path.name not in intent.quarantined
    ))


def _inbox_quarantines_from_intent(
    inbox: Path, intent: InboxClaimIntent
) -> dict[str, str]:
    """Find inbox files whose receipts durably record a quarantine outcome."""
    refused = inbox.with_name(f"{inbox.name}.refused")
    quarantined: dict[str, str] = {}
    for value in intent.receipts.values():
        if not isinstance(value, dict):
            continue
        receipt_name = value.get("receipt")
        published = value.get("published")
        if not isinstance(receipt_name, str) or not isinstance(published, str):
            continue
        receipt = _read_receipt(receipt_directory(inbox) / receipt_name)
        if receipt is None or receipt["state"] != "quarantined":
            continue
        expected_refused = str(refused / published)
        if (
            receipt.get("published") != published
            or receipt.get("refused") != expected_refused
        ):
            raise LedgerError(
                f"quarantined receipt for {published} does not name its expected "
                f"refused path {expected_refused}"
            )
        reason = receipt["reason"]
        previous = quarantined.get(published)
        if previous is not None and previous != reason:
            raise LedgerError(
                f"quarantined receipts for {published} record different reasons"
            )
        quarantined[published] = reason
    return quarantined


def _write_quarantined_inbox_receipts(
    inbox: Path,
    receipt_ids: dict[str, str | dict[str, str]],
    quarantined: dict[str, str],
) -> None:
    """Persist terminal receipts before moving any refused inbox bytes."""
    refused = inbox.with_name(f"{inbox.name}.refused")
    for value in receipt_ids.values():
        if not isinstance(value, dict):
            continue
        published = value["published"]
        reason = quarantined.get(published)
        if reason is None:
            continue
        receipt_name = value.get("receipt")
        if not isinstance(receipt_name, str):
            raise LedgerError(
                f"claim receipt for {published} has no durable receipt filename"
            )
        record = {
            "state": "quarantined",
            "published": published,
            "id": value["id"],
            "reason": reason,
            "refused": str(refused / published),
        }
        existing = _read_receipt(receipt_directory(inbox) / receipt_name)
        if existing is not None and existing["state"] == "quarantined":
            if any(existing.get(key) != record[key] for key in record):
                raise LedgerError(
                    f"quarantined receipt {receipt_name} conflicts with the claim"
                )
            continue
        if existing is not None and "part" in existing:
            record["part"] = existing["part"]
        _write_receipt(receipt_directory(inbox) / receipt_name, record)


def _recover_inbox_quarantines(
    ctx: CommandContext,
    claim: Path, inbox: Path, intent: InboxClaimIntent
) -> InboxClaimIntent:
    """Finish receipt-recorded inbox quarantines and trim the claim to kept files."""
    quarantined = _inbox_quarantines_from_intent(inbox, intent)
    if not quarantined:
        return intent

    # Complete every receipt before the first move. A crash during this loop is
    # replayable because at least one already-written terminal receipt names the
    # file and this function repairs the remaining receipts on the next pass.
    _write_quarantined_inbox_receipts(inbox, intent.receipts, quarantined)

    _relocate_quarantined_files(
        claim,
        inbox.with_name(f"{inbox.name}.refused"),
        quarantined,
        directory_kind="inbox filings",
        missing_kind="inbox filing",
    )

    quarantined_ids = {
        value["id"]
        for value in intent.receipts.values()
        if isinstance(value, dict) and value["published"] in quarantined
    }
    claimed = tuple(path for path in intent.claimed if path.name not in quarantined)
    kept = replace(
        intent,
        claimed=claimed,
        ids=sorted(set(intent.ids) - quarantined_ids),
        receipt_ids={
            key: value
            for key, value in intent.receipts.items()
            if not isinstance(value, dict) or value["published"] not in quarantined
        },
        fixed=None if intent.fixed is None else intent.fixed - quarantined_ids,
        provisional_ids=_kept_claim_provisional_ids(
            intent, {path.name for path in claimed}
        ),
    )
    _save_claim_intent(ctx, claim, kept)
    return kept


def _immediate_entry_id(
    identifier: str,
    published: str,
    index: int,
    count: int,
    receipt_ids: dict[str, str | dict[str, str]] | None,
) -> str | None:
    """Map a placeholder to its allocation, including older dict keys.

    Unmappable placeholders in legacy intents use id presence alone in the proof.
    """
    if identifier != PENDING_ID:
        return identifier
    if receipt_ids is None:
        return None
    key = published if count == 1 else f"{published}#{index}"
    record = receipt_ids.get(key)
    if not isinstance(record, dict) and count == 1:
        matching = [
            value
            for value in receipt_ids.values()
            if isinstance(value, dict) and value["published"] == published
        ]
        record = matching[0] if len(matching) == 1 else None
    if isinstance(record, dict) and record["published"] == published:
        return record["id"]
    return None


def _claim_release_records(
    claim: Path,
    spool: Path,
    claimed: list[Path],
    receipt_ids: dict[str, str | dict[str, str]] | None,
    proven_ids: Collection[str],
) -> list[tuple[str, str, str]]:
    """Check intent/file agreement without writing receipts or releasing files."""
    records = (
        _receipt_records_from_intent(claim, receipt_ids) if receipt_ids else []
    )
    recorded = {published for _receipt, published, _identifier in records}
    unrecorded: list[str] = []
    for path in claimed:
        if receipt_ids is not None and path.name not in recorded:
            unrecorded.append(path.name)
            continue
        try:
            text = path.read_text(encoding="utf-8")
        except FileNotFoundError:
            continue
        except (OSError, UnicodeError) as exc:
            raise LedgerError(
                f"could not read {path} while releasing {claim}: {exc}"
            ) from exc
        carried = header_ids(text)
        headers = _unfenced_header_matches(text)[1]
        for index, (_heading, _header, match) in enumerate(headers):
            if match.group("id") != PENDING_ID:
                continue
            identifier = _immediate_entry_id(
                PENDING_ID, path.name, index, len(headers), receipt_ids
            )
            if identifier is not None:
                carried.add(identifier)
            elif receipt_ids is None:
                carried.update(proven_ids)
        recorded_ids = {
            identifier
            for _receipt, published, identifier in records
            if published == path.name
        }
        if (
            not carried
            or not carried.issubset(proven_ids)
            or not recorded_ids.issubset(carried)
        ):
            unrecorded.append(path.name)
    if unrecorded:
        raise LedgerError(
            f"{', '.join(sorted(unrecorded))} in {claim} carries no recorded entry; "
            f"the claim is kept — move it back to {spool} by hand, then retry"
        )
    return records


def _claimed_entry_finding(
    entry_text: str, ledger: LedgerSnapshot
) -> Finding | None:
    """Return exactly one valid claimed finding, allowing its pending allocation."""
    parsed, problems, vocabulary = parse(
        ledger.path, text=_entry_candidate_text(entry_text, ledger)
    )
    if (
        len(parsed) != 1
        or problems
        or validate(parsed, problems, vocabulary, allow_pending=True)
    ):
        return None
    return parsed[0]


def _entry_line_regions(
    text: str,
) -> list[tuple[str, tuple[str, ...], tuple[str, ...]]]:
    """Slice non-blank leading and body lines at the receipt parser's headings.

    Leading lines start after the preceding entry's header, or at the file start;
    body lines end before the next valid entry heading, or at EOF.
    """
    lines, headers, _orphans = _unfenced_header_matches(text)
    regions: list[tuple[str, tuple[str, ...], tuple[str, ...]]] = []
    previous_header = -1
    for index, (heading_index, header_index, match) in enumerate(headers):
        end = headers[index + 1][0] if index + 1 < len(headers) else len(lines)
        leading = tuple(
            line for line in lines[previous_header + 1:heading_index] if line.strip()
        )
        body = tuple(line for line in lines[header_index + 1:end] if line.strip())
        regions.append((match.group("id"), leading, body))
        previous_header = header_index
    return regions


def _claimed_file_content_proven(
    path: Path,
    ledger: LedgerSnapshot,
    actual: dict[str, Finding],
    ledger_regions: dict[str, tuple[tuple[str, ...], tuple[str, ...]]],
    entry_id: Callable[[str, int, int, FindingExpectation], str | None],
    *,
    unmapped_entry: Callable[
        [FindingExpectation, tuple[str, ...], tuple[str, ...]], bool
    ] | None = None,
) -> bool:
    """Prove a claimed file's structure and ordered whole-file ledger coverage."""
    try:
        text = _merge_source(path, ledger)
        parsed, problems, _vocabulary = parse(
            ledger.path, text=_entry_candidate_text(text, ledger)
        )
        _lines, _headers, orphans = _unfenced_header_matches(text)
        entries = _receipt_entry_texts(text)
        regions = _entry_line_regions(text)
        if (
            problems
            or not entries
            or len(parsed) != len(entries)
            or any(finding.controller_export for finding in parsed)
            or orphans
            or len(regions) != len(entries)
        ):
            return False
        for index, entry_text in enumerate(entries):
            finding = _claimed_entry_finding(entry_text, ledger)
            if finding is None or finding.controller_export:
                return False
            _identifier, leading, raw_body = regions[index]
            prefix = leading if index == 0 else ()
            expected = _finding_expectation(finding)
            identifier = entry_id(path.name, index, len(entries), expected)
            if identifier is None:
                if unmapped_entry is None or not unmapped_entry(expected, prefix, raw_body):
                    return False
                continue
            finding = actual.get(identifier)
            if finding is None or not _finding_identity_preserved(expected, finding):
                return False
            ledger_region = ledger_regions.get(identifier)
            if ledger_region is None:
                return False
            ledger_leading, ledger_body = ledger_region
            if not _ordered_content_preserved(prefix, ledger_leading):
                return False
            if not _ordered_content_preserved(raw_body, ledger_body):
                return False
    except LedgerReadRefused:
        raise
    except _READ_ERRORS_LEDGER:
        return False
    return True


def _immediate_claim_content_proven(
    claim: Path, ledger: LedgerSnapshot, intent: InboxClaimIntent
) -> bool:
    """Prove ordered content coverage with insertions allowed, not write provenance.

    Each entry's body lines must occur within its ledger span, and a file's leading
    lines must occur before its first entry's ledger heading.
    Unmapped legacy placeholders retain id-presence proof only when their parser
    body accounts for every source line beyond the title and consumed header.
    """
    try:
        findings, _problems, _vocabulary = ledger.parsed
        ledger_regions = {
            identifier: (leading, body)
            for identifier, leading, body in _entry_line_regions(ledger.text)
        }
    except LedgerError as exc:
        raise LedgerError(
            f"could not parse ledger {ledger.path} while recovering {claim}: {exc}"
        ) from exc
    actual = {finding.id: finding for finding in findings}
    current_ids = header_ids(ledger.text)
    dict_records = any(isinstance(value, dict) for value in intent.receipts.values())
    claimed_names = {path.name for path in intent.claimed}
    for record in intent.receipts.values():
        if (
            isinstance(record, dict)
            and record["published"] not in claimed_names
            and record["id"] not in current_ids
        ):
            return False

    def unmapped_entry(
        expected: FindingExpectation, prefix: tuple[str, ...], raw_body: tuple[str, ...]
    ) -> bool:
        # Older intents cannot map a placeholder to its minted id.
        if dict_records or not all(item in current_ids for item in intent.ids):
            return False
        return not prefix and _ordered_content_preserved(raw_body, expected.body)

    def entry_id(
        name: str, index: int, count: int, expected: FindingExpectation
    ) -> str | None:
        return _immediate_entry_id(
            expected.identifier, name, index, count, intent.receipt_ids
        )

    for path in intent.claimed:
        if not _claimed_file_content_proven(
            path, ledger, actual, ledger_regions, entry_id,
            unmapped_entry=unmapped_entry,
        ):
            return False
    return True


def _complete_claim(
    ctx: CommandContext,
    claim: Path,
    spool: Path,
    claimed: list[Path],
    records: list[tuple[str, str, str]],
    *,
    publish_locked: bool,
) -> None:
    """Write terminal receipts and release an agreeing, content-proven claim."""
    if records:
        _write_merged_receipts(spool, records)
    release_spool(ctx, claim, spool, claimed, publish_locked=publish_locked)


def _write_merged_receipts(inbox: Path, records: list[tuple[str, str, str]]) -> None:
    """Record the consumer outcome for each claimed filing."""
    for receipt_name, published, identifier in records:
        path = receipt_directory(inbox) / receipt_name
        existing = _read_receipt(path)
        if existing is not None and existing["state"] == "merged":
            if (
                existing.get("published") != published
                or existing.get("id") != identifier
            ):
                raise LedgerError(
                    f"merged receipt {path} does not match the claimed outcome"
                )
            continue
        record = {"state": "merged", "published": published, "id": identifier}
        if existing is not None and "part" in existing:
            record["part"] = existing["part"]
        _write_receipt(path, record)


def _receipt_records_from_intent(
    claim: Path,
    receipt_ids: dict[str, str | dict[str, str]],
    *,
    keys: Collection[str] | None = None,
) -> list[tuple[str, str, str]]:
    """Reconstruct merged receipts from the durable claim intent."""
    claimed = sorted(claim.glob("*.md"))
    selected = set(keys) if keys is not None else set(receipt_ids)
    records: list[tuple[str, str, str]] = []
    for filing_key, receipt in receipt_ids.items():
        if filing_key not in selected:
            continue
        if isinstance(receipt, dict):
            receipt_name = receipt.get("receipt", f"{filing_key}.json")
            records.append((receipt_name, receipt["published"], receipt["id"]))
            continue

        # Intents written before the published name was persisted still need a
        # scan. A receipt that cannot be mapped to exactly one claimed file
        # REFUSES below and preserves the claim. Releasing it instead reports
        # success while destroying the id mapping the receipt exists to carry,
        # and a released claim cannot be retried; a preserved one can.
        identifier = receipt
        matching: list[Path] = []
        for path in claimed:
            try:
                content = path.read_text(encoding="utf-8")
            except (OSError, UnicodeError) as exc:
                raise LedgerError(
                    f"claim intent {claim} could not read {path} while mapping "
                    f"receipt {filing_key}: {exc}"
                ) from exc
            if identifier in header_ids(content):
                matching.append(path)
        if len(matching) != 1:
            raise LedgerError(
                f"claim intent {claim} cannot map receipt {filing_key} to "
                "exactly one claimed file; refusing to release the claim"
            )
        records.append((f"{filing_key}.json", matching[0].name, identifier))
    return records


def _receipt_intent_key_is_valid(key: object) -> bool:
    """Validate a receipt-intent key from either the current or legacy format."""
    if not isinstance(key, str):
        return False
    if re.fullmatch(r"[0-9a-f]{64}", key):
        return True
    path_name, separator, entry_index = key.partition("#")
    return (
        path_name.endswith(".md")
        and Path(path_name).name == path_name
        and (not separator or entry_index.isdecimal())
    )


def _validate_answers_files(
    claim: Path,
    files: object,
    ids: list[str],
    quarantined: Collection[str],
) -> tuple[dict[str, dict[str, object]], tuple[str, ...]]:
    """Validate and authenticate the recorded effect of an answers claim.

    Returns the records and the names of recorded files that cannot be read.
    """
    if not isinstance(files, dict):
        raise ValueError("files must be an object")
    if len(ids) != len(set(ids)) or set(ids) != {
        value.get("id")
        for value in files.values()
        if isinstance(value, dict) and isinstance(value.get("id"), str)
    }:
        raise ValueError("files ids do not match ids")
    result: dict[str, dict[str, object]] = {}
    for name, value in files.items():
        if (
            not isinstance(name, str)
            or not name.endswith(".md")
            or name in {".", ".."}
            or Path(name).name != name
        ):
            raise ValueError("invalid answers file name")
        if not isinstance(value, dict):
            raise ValueError("answers file records must be objects")
        identifier = value.get("id")
        # A fresh unreadable answer cannot reveal its id or answer class.  The
        # caller records an explicit tombstone so the durable quarantine name is
        # still a member of ``files``; prepared claims retain their real id and
        # continue through the full schema below.
        if name in quarantined and identifier is None:
            if value.get("kind") != "quarantine":
                raise ValueError("invalid quarantined answer record")
            result[name] = value
            continue
        blocked = value.get("blocked")
        status = value.get("status")
        kind = value.get("kind")
        evidence = value.get("evidence")
        previous_occurrences = value.get("previous_occurrences")
        previous_line_occurrences = value.get("previous_line_occurrences")
        if not isinstance(identifier, str) or ID_RE.fullmatch(identifier) is None:
            raise ValueError("invalid answers file id")
        if not isinstance(blocked, str) or classify_blocker(blocked) != BLOCKER_ANSWERABLE:
            raise ValueError("answers file blocker is not answerable")
        if not isinstance(status, str) or status not in STATUSES:
            raise ValueError("invalid answers file status")
        if kind != "decision":
            raise ValueError("invalid answers file kind")
        if (
            not isinstance(evidence, list)
            or not evidence
            or not all(isinstance(line, str) for line in evidence)
        ):
            raise ValueError("invalid answers file evidence")
        if (
            not isinstance(previous_occurrences, int)
            or isinstance(previous_occurrences, bool)
            or previous_occurrences < 0
        ):
            raise ValueError("invalid previous evidence occurrence count")
        if not isinstance(previous_line_occurrences, dict):
            raise ValueError("invalid previous evidence line counts")
        distinct_evidence = set(evidence)
        if set(previous_line_occurrences) != distinct_evidence:
            raise ValueError("previous evidence line counts do not match evidence")
        if any(
            not isinstance(count, int)
            or isinstance(count, bool)
            or count < 0
            for count in previous_line_occurrences.values()
        ):
            raise ValueError("invalid previous evidence line count")
        result[name] = value

    record_ids = {
        cast(str, value["id"])
        for value in result.values()
        if isinstance(value.get("id"), str)
    }
    if len(record_ids) != sum(
        1 for value in result.values() if isinstance(value.get("id"), str)
    ):
        raise ValueError("duplicate answers file ids")

    unreadable: list[str] = []
    for name, value in result.items():
        path = claim / name
        if name in quarantined or _entry_state(path) == _ENTRY_ABSENT:
            continue
        try:
            parsed = _parse_answer_file(path)
        except (OSError, UnicodeError):
            unreadable.append(name)
            continue
        if parsed is None:
            raise LedgerError(f"could not read {path}: invalid answer file")
        identifier, bullet = parsed
        if identifier != value["id"]:
            raise LedgerError(
                f"could not read {path}: answer id {identifier} does not match "
                f"recorded id {value['id']}"
            )
        if bullet != value["evidence"]:
            raise LedgerError(
                f"could not read {path}: recorded evidence does not match the "
                "answer file"
            )
    return result, tuple(unreadable)


def _claim_receipt_ids(
    record: Mapping[str, object],
) -> dict[str, str | dict[str, str]] | None:
    """The receipt map of a record; a plain string value is the legacy form."""
    raw_receipts = record.get("receipt_ids")
    if raw_receipts is None:
        return None
    if not isinstance(raw_receipts, dict):
        raise TypeError("receipt_ids must be an object")
    receipt_ids: dict[str, str | dict[str, str]] = {}
    for filing_key, receipt in raw_receipts.items():
        if not _receipt_intent_key_is_valid(filing_key):
            raise ValueError("invalid receipt_ids key")
        if isinstance(receipt, str):
            if ID_RE.fullmatch(receipt) is None:
                raise ValueError("invalid receipt id")
            receipt_ids[filing_key] = receipt
            continue
        if not isinstance(receipt, dict):
            raise TypeError("receipt_ids values must be objects")
        if set(receipt) not in (
            {"id", "published"},
            {"id", "published", "receipt"},
        ):
            raise ValueError("invalid receipt record")
        identifier = receipt.get("id")
        published = receipt.get("published")
        receipt_name = receipt.get("receipt")
        if (
            not isinstance(identifier, str)
            or ID_RE.fullmatch(identifier) is None
            or not isinstance(published, str)
            or not published
            or Path(published).name != published
            or (
                receipt_name is not None
                and (
                    not isinstance(receipt_name, str)
                    or not receipt_name.endswith(".json")
                    or Path(receipt_name).name != receipt_name
                )
            )
        ):
            raise ValueError("invalid receipt record")
        receipt_ids[filing_key] = {
            "id": identifier,
            "published": published,
            **({"receipt": receipt_name} if receipt_name is not None else {}),
        }
    return receipt_ids


def _claim_provisional_ids(
    record: Mapping[str, object],
) -> dict[str, set[str]] | None:
    raw_provisional = record.get("provisional_ids")
    if raw_provisional is None:
        return None
    if not isinstance(raw_provisional, dict):
        raise TypeError("provisional_ids must be an object")
    for name in raw_provisional:
        if not name.endswith(".md") or Path(name).name != name:
            raise ValueError("invalid provisional_ids record")
    return {
        name: set(_claim_id_list(identifiers, "provisional_ids record"))
        for name, identifiers in raw_provisional.items()
    }


@dataclass(frozen=True)
class _ClaimFields:
    """The validated fields whose shape does not depend on the kind of claim."""

    phase: str
    ids: list[str]
    receipt_ids: dict[str, str | dict[str, str]] | None
    fixed: set[str] | None
    provisional_ids: dict[str, set[str]] | None
    manual_repair: bool
    refused: bool


def _claim_fields(record: Mapping[str, object], *, strict: bool) -> _ClaimFields:
    """Validate one record; without ``strict`` a malformed id list reads as empty."""
    phase = record["phase"]
    if phase not in {"claimed", "prepared"}:
        raise ValueError(f"unknown phase {phase!r}")
    receipt_ids = _claim_receipt_ids(record)
    raw_ids = record.get("ids")
    if raw_ids is None:
        ids = [
            receipt["id"] if isinstance(receipt, dict) else receipt
            for receipt in (receipt_ids or {}).values()
        ]
    elif strict:
        ids = _claim_id_list(raw_ids, "ids")
        if len(ids) != len(set(ids)):
            raise ValueError("duplicate ids")
    elif isinstance(raw_ids, list) and all(isinstance(item, str) for item in raw_ids):
        ids = list(raw_ids)
    else:
        ids = []
    raw_fixed = record.get("fixed")
    fixed: set[str] | None = None
    if raw_fixed is not None:
        try:
            fixed = set(_claim_id_list(raw_fixed, "fixed ids"))
        except ValueError:
            if strict:
                raise
            fixed = set()
    return _ClaimFields(
        phase=cast(str, phase),
        ids=ids,
        receipt_ids=receipt_ids,
        fixed=fixed,
        provisional_ids=_claim_provisional_ids(record),
        manual_repair=_claim_flag(record, "manual_repair"),
        refused=_claim_flag(record, "refused"),
    )


def _carried_fields(
    record: Mapping[str, object], interpreted: Collection[str]
) -> dict[str, object]:
    return {name: value for name, value in record.items() if name not in interpreted}


def _parse_inbox_claim_intent(
    record: Mapping[str, object], claimed: tuple[Path, ...], *, strict: bool
) -> InboxClaimIntent:
    if "files" in record or record.get("quarantined") is not None:
        raise ValueError("files and quarantined belong to an answers claim")
    fields = _claim_fields(record, strict=strict)
    return InboxClaimIntent(
        phase=fields.phase,
        claimed=claimed,
        ids=fields.ids,
        receipt_ids=fields.receipt_ids,
        fixed=fields.fixed,
        provisional_ids=fields.provisional_ids,
        refused=fields.refused,
        carried=_carried_fields(
            record,
            {"phase", "ids", "receipt_ids", "fixed", "provisional_ids", "refused"},
        ),
    )


def _parse_answers_claim_intent(
    claim: Path,
    record: Mapping[str, object],
    claimed: tuple[Path, ...],
    *,
    strict: bool,
) -> AnswersClaimIntent:
    fields = _claim_fields(record, strict=strict)
    raw_quarantined = record.get("quarantined")
    quarantined: dict[str, str] = {}
    if raw_quarantined is not None:
        if not isinstance(raw_quarantined, dict):
            raise TypeError("quarantined must be an object")
        for name, reason in raw_quarantined.items():
            if not isinstance(reason, str) or not reason:
                raise ValueError("invalid quarantined record")
            quarantined[name] = reason
    files = None
    unreadable: tuple[str, ...] = ()
    if "files" in record:
        files, unreadable = _validate_answers_files(
            claim, record["files"], fields.ids, quarantined
        )
        # Prepared claims carry a complete file record for every answer,
        # including a file discovered unreadable during recovery.  A
        # direct apply may have no readable id to record at all; its
        # quarantine-only intent is the one explicit empty-files case.
        if any(name not in files for name in quarantined):
            raise ValueError("quarantined file is absent from files")
    elif quarantined:
        raise ValueError("quarantined requires files")
    return AnswersClaimIntent(
        phase=fields.phase,
        claimed=claimed,
        ids=fields.ids,
        files=files,
        quarantined=quarantined,
        manual_repair=fields.manual_repair,
        unreadable=unreadable,
        carried=_carried_fields(
            record, {"phase", "ids", "files", "quarantined", "manual_repair"}
        ),
    )


@contextmanager
def _claim_intent_errors(claim: Path) -> Iterator[None]:
    """Refuse an unreadable or malformed intent under its path."""
    try:
        yield
    except _MERGE_INTENT_ERRORS as exc:
        raise LedgerError(
            f"could not read {_claim_intent_path(claim)}: {exc}"
        ) from exc


def _read_claim_record(
    claim: Path,
) -> tuple[dict[str, object], tuple[Path, ...]] | None:
    """Read a claim's raw intent and its members; None when neither exists."""
    if not _entry_exists(claim, directory=True):
        return None
    claimed = tuple(sorted(claim.glob("*.md")))
    # The claim itself was proven present above; a missing or dangling intent
    # with claimed members is refused just below, while one without members is
    # handled by the caller.
    if not _claim_intent_path(claim).exists():
        if not claimed:
            return None
        raise LedgerError(
            f"a claim at {claim} has no {MERGE_INTENT_NAME}; it predates durable "
            "claim recovery. Restore or inspect it before retrying."
        )
    with _claim_intent_errors(claim):
        return _load_claim_record(claim), claimed


def _read_inbox_claim_intent(
    claim: Path, *, strict: bool = True
) -> InboxClaimIntent | None:
    """Read and validate one inbox claim intent. Never writes."""
    read = _read_claim_record(claim)
    if read is None:
        return None
    with _claim_intent_errors(claim):
        return _parse_inbox_claim_intent(*read, strict=strict)


def _read_answers_claim_intent(
    claim: Path, *, strict: bool = True
) -> AnswersClaimIntent | None:
    """Read and validate one answers claim intent. Never writes."""
    read = _read_claim_record(claim)
    if read is None:
        return None
    with _claim_intent_errors(claim):
        return _parse_answers_claim_intent(claim, *read, strict=strict)


def _drop_empty_claim(ctx: CommandContext, claim: Path) -> None:
    _remove_claim_intent(ctx, claim)
    claim.rmdir()


def _recover_answers_claim(ctx: CommandContext, claim: Path, spool: Path) -> None:
    """Quarantine what a stranded answers claim names, and return the rest."""
    if not _entry_exists(claim, directory=True):
        return
    intent = _read_answers_claim_intent(claim, strict=False)
    if intent is not None:
        intent = _quarantine_claim_files(ctx, claim, spool, intent)
        spool.mkdir(parents=True, exist_ok=True)
        for path in intent.claimed:
            _return_claimed_file(path, spool, None)
    _drop_empty_claim(ctx, claim)


def _recover_inbox_claim(
    ctx: CommandContext,
    claim: Path,
    spool: Path,
    ledger: Path,
    *,
    publish_locked: bool = False,
    durable_replay: bool = False,
) -> None:
    """Finish or replay a stranded inbox claim using its durable intent record."""
    if not _entry_exists(claim, directory=True):
        return

    intent = _read_inbox_claim_intent(claim, strict=False)
    if intent is None:
        _drop_empty_claim(ctx, claim)
        return
    intent = _recover_inbox_quarantines(ctx, claim, spool, intent)
    claimed = list(intent.claimed)
    if intent.phase == "prepared" and intent.ids:
        try:
            ledger_before = _read_snapshot(ctx, ledger)
        except (OSError, UnicodeError) as exc:
            raise LedgerError(
                f"could not read ledger {ledger} while recovering {claim}: {exc}"
            ) from exc
        if set(intent.ids) <= header_ids(ledger_before.text):
            records = _claim_release_records(
                claim, spool, claimed, intent.receipt_ids, intent.ids,
            )
            if _immediate_claim_content_proven(claim, ledger_before, intent):
                _complete_claim(
                    ctx,
                    claim,
                    spool,
                    claimed,
                    records,
                    publish_locked=publish_locked,
                )
                print(
                    f"NOTE completed stranded batch from {claim}; the ledger already "
                    "contains every recorded id",
                    file=sys.stderr,
                )
                return

    # Immediate replay must never resemble an interrupted release. Deferred
    # prepared claims go through reconciliation, which refuses missing filings
    # rather than completing by id presence, so deferred replay needs no sync.
    if durable_replay:
        try:
            if intent.phase == "prepared":
                _open_claim_intent(ctx, claim)
            _fsync_directory(claim)
        except OSError as exc:
            raise LedgerError(f"could not durably prepare replay of {claim}: {exc}") from exc

    # The work returns first, then the intent and claim disappear.
    spool.mkdir(parents=True, exist_ok=True)
    for path in claimed:
        _return_claimed_file(path, spool, spool.with_suffix(".md"))
    _drop_empty_claim(ctx, claim)


def _return_claimed_file(path: Path, spool: Path, legacy: Path | None) -> None:
    """Move one claimed file back to where the next merge-inbox claims it again.

    The legacy inbox returns to its own path: in the spool its name would read
    as a misnamed filing, which `claim_spool` refuses.
    """
    if legacy is None or path.name != legacy.name:
        os.rename(path, spool / path.name)
        return
    if legacy.exists():
        raise LedgerError(
            f"cannot return {path} to {legacy}: a new legacy inbox exists there; "
            f"merge the two by hand, then retry — {path.parent} is kept"
        )
    os.rename(path, legacy)


def _release_spool_contents(
    ctx: CommandContext, claim: Path, spool: Path, claimed: list[Path]
) -> None:
    """Remove claimed files and the claim, leaving spool-directory cleanup aside."""
    for path in claimed:
        path.unlink(missing_ok=True)
    _remove_claim_intent(ctx, claim)
    claim.rmdir()


def release_spool(
    ctx: CommandContext,
    claim: Path,
    spool: Path,
    claimed: list[Path],
    *,
    publish_locked: bool = False,
) -> None:
    """Drop the claim and the spool directory once a batch is consumed.

    The spool is transient published work, not a drain-running signal, so an empty
    directory should be removed after a successful merge. ENOTEMPTY is expected
    rather than exceptional: a writer may publish between the claim and here, and
    that entry belongs to the next batch.
    """
    # Cleanup follows the ledger commit, so failures are warnings and not retries.
    try:
        _release_spool_contents(ctx, claim, spool, claimed)
    except OSError as exc:
        print(
            f"WARN ledger write committed but could not clean up claim {claim}: {exc}",
            file=sys.stderr,
        )
        return

    def remove_spool() -> None:
        try:
            spool.rmdir()
        except FileNotFoundError:
            pass
        except OSError as exc:
            if exc.errno != errno.ENOTEMPTY:
                print(
                    f"WARN ledger write committed but could not remove spool "
                    f"{spool}: {exc}",
                    file=sys.stderr,
                )

    if publish_locked:
        remove_spool()
    else:
        try:
            with _publish_lock(publish_lock_path(spool)):
                remove_spool()
        except LedgerError as exc:
            print(
                f"WARN ledger write committed but could not lock spool {spool} "
                f"for cleanup: {exc}",
                file=sys.stderr,
            )


def _ledger_lock_busy_message(lock: Path, waited_seconds: float) -> str:
    """Format the shared busy diagnostic for command and settle refusals."""
    return (
        f"ledger lock {lock}: another ledger writer still holds it after "
        f"{waited_seconds:.2f}s of retries (window "
        f"{LEDGER_LOCK_WAIT_SECONDS:.2f}s)."
    )


def _report_ledger_lock_busy(lock: Path, waited_seconds: float) -> int:
    """Report that another ledger writer still owns the shared lock."""
    print(f"FAIL {_ledger_lock_busy_message(lock, waited_seconds)}", file=sys.stderr)
    return 1


def _merge_source(path: Path, ledger: LedgerSnapshot) -> str:
    """Read, refuse and normalise one claimed filing before it enters the ledger."""
    try:
        text = path.read_text(encoding="utf-8").strip()
    except (OSError, UnicodeError) as exc:
        raise LedgerError(f"could not read claimed filing {path}: {exc}") from exc
    marker = _answer_evidence_marker(_unfenced_text(text))
    if marker is not None:
        raise LedgerError(
            f"{path} carries '{marker}' answer evidence; only the answer route "
            "may write it"
        )
    try:
        findings, problems, _vocabulary = parse(
            ledger.path, text=_entry_candidate_text(text, ledger)
        )
    except LedgerError as exc:
        raise LedgerError(f"could not parse claimed filing {path}: {exc}") from exc
    if len(findings) == 1 and problems:
        raise LedgerError(f"claimed filing {path} is invalid: {'; '.join(problems)}")
    return text


def _receipt_entry_texts(text: str) -> list[str]:
    """Return each exact entry body used to key a filing receipt."""
    headers = _unfenced_header_matches(text)[1]
    if len(headers) == 1:
        return [text]
    lines = text.splitlines(keepends=True)
    return [
        "".join(lines[heading_index:next_heading_index])
        for index, (heading_index, _header_index, _match) in enumerate(headers)
        for next_heading_index in [
            headers[index + 1][0] if index + 1 < len(headers) else len(lines)
        ]
    ]


def _merge_receipt_digests(inbox: Path, legacy: Path, claim: Path | None = None) -> set[str]:
    """Collect batch and orphan digests before the receipt directory is indexed."""
    paths = list(inbox.glob("*.md")) + list(inbox.glob(".*.part"))
    claimed = set(claim.glob("*.md")) if claim is not None else set()
    paths.extend(claimed)
    if legacy.exists():
        paths.append(legacy)
    digests: set[str] = set()
    for path in paths:
        try:
            text = path.read_text(encoding="utf-8")
        except OSError as exc:
            if path in claimed:
                raise LedgerError(
                    f"could not read claimed filing {path} while collecting receipt digests: {exc}"
                ) from exc
            continue
        except UnicodeError:
            continue
        entry_texts = _receipt_entry_texts(text) or [text]
        digests.update(
            hashlib.sha256(entry_text.encode("utf-8")).hexdigest()
            for entry_text in entry_texts
        )
    return digests


def _allocate_receipt_path(
    inbox: Path,
    index: ReceiptIndex,
    entry_text: str,
    published: str,
    identifier: str,
    allocated_names: set[str],
) -> Path:
    """Allocate one existing or new receipt to exactly one claimed entry."""
    digest = hashlib.sha256(entry_text.encode("utf-8")).hexdigest()
    for path, record in index.by_filing.get((digest, published), []):
        recorded_id = record.get("id")
        if recorded_id is not None and recorded_id != identifier:
            raise LedgerError(
                f"filing receipt {path} records conflicting id {recorded_id}; "
                f"the claimed entry was allocated {identifier}"
            )
        if path.name not in allocated_names:
            return path

    bare = _receipt_path(inbox, entry_text)
    if bare.name not in index.by_name and bare.name not in allocated_names:
        return bare
    return _receipt_path(inbox, entry_text, filing_token=_unique_suffix())


# ==== src/findings/reconcile.py: Settle prepared claims against HEAD and finalize them.

# Per-claim outcomes of the locked finalizers. The post-commit path can also
# see free-form ``busy: <detail>`` and ``exception: <detail>`` strings.
FINALIZE_OUTCOME_NONE = "none"
FINALIZE_OUTCOME_REPLAY = "replay"
FINALIZE_OUTCOME_FINALIZED = "finalized"
FINALIZE_OUTCOME_CLEANUP_FAILED = "cleanup-failed"
FINALIZE_OUTCOME_MANUAL_REPAIR = "manual-repair"
MANUAL_REPAIR_RETURN_CODE = 4


def _require_deferred_ledger_tracked(root: Path, ledger: Path) -> None:
    """Refuse deferred finalisation if its ledger stopped being commit-backed."""
    root = root.resolve()
    resolved = _resolved_repo_path(ledger)
    if not resolved.is_relative_to(root):
        raise LedgerError(
            f"{resolved} is no longer inside the repository; the deferred claim "
            "is kept"
        )
    relative = _repo_relative(resolved, root)
    tracked = _git_for_ledger(root, "ls-files", "--error-unmatch", "--", relative)
    if tracked.returncode == 1:
        raise LedgerError(
            f"{resolved} is no longer tracked; the deferred claim is kept"
        )
    if tracked.returncode != 0:
        raise LedgerError(
            f"fatal tracked-file probe: {_git_failure_detail(tracked)}"
        )


def _claim_finalisation_mode(
    ctx: CommandContext,
    ledger: Path, *, merge_without_intent: bool
) -> str:
    """Choose immediate compatibility or deferred durable claim finalisation."""
    if (
        os.environ.get(LEDGER_COMMIT_ENV) == "0"
        and os.environ.get("FINDINGS_CLAIM_FINALIZE") != "after-commit"
    ):
        return "immediate"
    if merge_without_intent:
        return "immediate"
    root = ctx.workspace.root.resolve()
    resolved = _resolved_repo_path(ledger)
    if not resolved.is_relative_to(root):
        return "immediate"
    relative = _repo_relative(resolved, root)
    tracked = _git_for_ledger(root, "ls-files", "--error-unmatch", "--", relative)
    if tracked.returncode == 1:
        return "immediate"
    if tracked.returncode != 0:
        raise LedgerError(f"fatal tracked-file probe: {_git_failure_detail(tracked)}")
    return "deferred"


def _claim_repeated_id(claim: Path, intent: InboxClaimIntent) -> str | None:
    """Refuse impossible receipt reuse before testing proof of an unwritten batch."""
    ids: set[str] = set()
    receipts: set[str] = set()
    repeated_id = None
    for filing_key, record in intent.receipts.items():
        assert isinstance(record, dict)
        identifier = record["id"]
        receipt_name = record.get("receipt", f"{filing_key}.json")
        if receipt_name in receipts:
            raise LedgerError(
                f"claim intent {_claim_intent_path(claim)} records {receipt_name} twice; "
                "the claim is kept — inspect it by hand"
            )
        if identifier in ids and repeated_id is None:
            repeated_id = identifier
        ids.add(identifier)
        receipts.add(receipt_name)
    return repeated_id


def _claim_entry_expectations(
    ctx: CommandContext,
    claim: Path, ledger: Path, intent: InboxClaimIntent
) -> dict[str, tuple[Path, FindingExpectation]]:
    """Parse every claimed entry and map it to exactly one intent record."""
    records_by_file: dict[str, list[str]] = {}
    for filing_key, record in intent.receipts.items():
        if not isinstance(record, dict):
            raise LedgerError(
                f"claim intent {_claim_intent_path(claim)} predates deferred "
                "finalisation; finish it with env -u FINDINGS_CLAIM_FINALIZE "
                "FINDINGS_LEDGER_COMMIT=0 findings.py merge-inbox (today's recovery), "
                "or inspect it by hand"
            )
        records_by_file.setdefault(record["published"], []).append(filing_key)

    repeated_id = _claim_repeated_id(claim, intent)
    if repeated_id is not None:
        raise LedgerError(
            f"claim intent {_claim_intent_path(claim)} records {repeated_id} twice; "
            "the claim is kept — inspect it by hand"
        )

    claimed_by_name = {path.name: path for path in intent.claimed}
    for published in records_by_file:
        if published not in claimed_by_name:
            raise LedgerError(
                f"recorded filing {published} is missing from {claim}; the claim is "
                "kept — if its receipt reads merged and HEAD holds that filing, "
                "remove the record by hand, otherwise restore the file"
            )

    result: dict[str, tuple[Path, FindingExpectation]] = {}
    ledger_now = _read_snapshot(ctx, ledger)
    for path in intent.claimed:
        if path.name not in records_by_file:
            raise LedgerError(
                f"{path} is in {claim} but not in its intent; move it back to "
                f"{claim.parent / claim.name.removesuffix('.claim')} by hand, then retry"
            )
        try:
            entries = _receipt_entry_texts(_merge_source(path, ledger_now))
        except LedgerReadRefused:
            raise
        except (OSError, UnicodeError, LedgerError) as exc:
            raise LedgerError(f"could not read {path} while reconciling {claim}: {exc}") from exc
        expected_keys = [
            path.name if len(entries) == 1 else f"{path.name}#{index}"
            for index in range(len(entries))
        ]
        actual_keys = sorted(records_by_file.get(path.name, []))
        if sorted(expected_keys) != actual_keys:
            raise LedgerError(
                f"{path} in {claim} holds entries its intent does not record; the "
                "claim is kept — inspect it by hand"
            )
        for filing_key, entry_text in zip(expected_keys, entries, strict=True):
            record = intent.receipts[filing_key]
            assert isinstance(record, dict)
            finding = _claimed_entry_finding(entry_text, ledger_now)
            if finding is None:
                raise LedgerError(
                    f"{path} in {claim} holds entries its intent does not record; the "
                    "claim is kept — inspect it by hand"
                )
            if finding.id not in {PENDING_ID, record["id"]}:
                raise LedgerError(
                    f"{path} in {claim} holds entries its intent does not record; "
                    "the claim is kept — inspect it by hand"
                )
            expected = _finding_expectation(finding)
            if finding.id == PENDING_ID:
                # The intent is durable before a rewritten claim file. A crash in
                # that window leaves the placeholder behind with the allocated
                # id already recorded in the intent.
                expected = replace(expected, identifier=record["id"])
            result[filing_key] = (path, expected)

    if set(result) != set(intent.receipts):
        raise LedgerError(
            f"{claim} holds entries its intent does not record; the claim is kept — "
            "inspect it by hand"
        )
    return result


def _reset_nonfixed_ids(text: str, fixed: Collection[str]) -> str:
    """Return an adopted filing with provisional allocated ids pending again."""
    fixed_ids = set(fixed)
    lines, headers, _orphans = _unfenced_header_matches(text)
    for _heading_index, index, match in headers:
        identifier = match.group("id")
        if identifier != PENDING_ID and identifier not in fixed_ids:
            lines[index] = lines[index].replace(identifier, PENDING_ID, 1)
    return "\n".join(lines)


def _reconcile_prepared_claim(
    ctx: CommandContext,
    claim: Path,
    spool: Path,
    intent: InboxClaimIntent | AnswersClaimIntent,
    head: LedgerSnapshot | None,
    working_text: str,
    *,
    records: Mapping[str, tuple[Path, object]],
    classify: Callable[[object, str | None, str], str],
    finish_present: Callable[[Collection[str]], None],
    without: Callable[[Collection[str]], InboxClaimIntent | AnswersClaimIntent],
    waiting_message: Callable[[Path, str], str],
    missing_message: Callable[[Path, str], str],
) -> Reconciliation:
    """Run the crash-safe lifecycle shared by inbox and answers claims.

    ``records`` holds one record per entry of every claimed file, and ``without``
    returns the intent that no longer names the given ones.
    """
    if intent.phase != "prepared":
        raise LedgerError(
            f"claim intent {_claim_intent_path(claim)} has phase {intent.phase!r}; "
            "the claim is kept — inspect it by hand"
        )

    claimed_paths = set(intent.claimed)
    keys_by_path: dict[Path, list[str]] = {}
    for key, (path, _record) in records.items():
        keys_by_path.setdefault(path, []).append(key)
        if path not in claimed_paths:
            raise LedgerError(missing_message(path, key))
    for path in intent.claimed:
        if path not in keys_by_path:
            raise LedgerError(
                f"{path} is in {claim} but not in its intent; move it back to "
                f"{spool} by hand, then retry"
            )

    head_text = head.text if head is not None else None
    states: dict[str, str] = {}
    path_states: dict[Path, set[str]] = {}
    for key, (path, record) in records.items():
        state = classify(record, head_text, working_text)
        states[key] = state
        path_states.setdefault(path, set()).add(state)

    for path, path_state in path_states.items():
        if len(path_state) != 1:
            raise LedgerError(
                f"{path} in {claim} holds entries in different durability states; "
                "the claim is kept — inspect it by hand"
            )
        state = next(iter(path_state))
        if state == "waiting":
            raise LedgerError(waiting_message(path, keys_by_path[path][0]))

    present_keys = [key for key, state in states.items() if state == "present"]
    absent = [
        path
        for path, path_state in path_states.items()
        if path_state == {"absent"}
    ]
    if present_keys:
        finish_present(present_keys)
        _save_claim_intent(ctx, claim, without(present_keys))
        for path, path_state in path_states.items():
            if path_state == {"present"}:
                path.unlink()

    present_paths = {
        path for path, path_state in path_states.items() if path_state == {"present"}
    }
    remaining_paths = [
        path
        for path in intent.claimed
        if _entry_state(path) != _ENTRY_ABSENT and path not in present_paths
    ]
    if not remaining_paths:
        release_spool(ctx, claim, spool, [], publish_locked=True)
        return Reconciliation([], {}, set(), not claim.exists())
    return Reconciliation(absent, {}, set(), False)


def _active_clone_allocation_root(ctx: CommandContext, ledger: Path) -> Path | None:
    """Return the clone root only while this process holds its id fence."""
    root = _clone_id_allocation_root(ctx, ledger)
    return None if root is None else _HELD_ID_FENCES.get(str(_clone_id_fence_lock(root)))


def _head_partly_holds(
    expected: FindingExpectation, head: Finding, head_findings: Collection[Finding]
) -> bool:
    """Whether HEAD carries any of the claimed filing's own text.

    A title, the whole filing under another id, or a body line that only the
    colliding HEAD entry carries is a content conflict, not an id collision:
    renumbering then would write the same finding twice.
    """
    if head.title == expected.title:
        return True
    if any(_finding_identity_preserved(expected, finding) for finding in head_findings):
        return True
    line_owners: dict[str, int] = {}
    for finding in head_findings:
        for line in {line.strip() for line in finding.body if line.strip()}:
            line_owners[line] = line_owners.get(line, 0) + 1
    head_lines = {line.strip() for line in head.body}
    return any(
        line.strip() in head_lines and line_owners.get(line.strip()) == 1
        for line in expected.body
        if line.strip()
    )


def _claim_never_committed_under(
    root: Path, ledger: Path, expected: FindingExpectation
) -> bool:
    """Prove from history that no commit held this filing under its provisional id.

    A claim can stay ``prepared`` after its commit landed (cleanup failed), and a
    later edit can then replace that entry wholesale. Every commit that changed
    the count of the id's header or of the claimed title text is inspected, which
    also catches a replacement that kept the header. An unreadable history
    refuses with git's cause.
    """
    root = root.resolve()
    relative = _repo_relative(_resolved_repo_path(ledger), root)
    commits: list[str] = []
    # The bare title, not its heading line: the parser normalises heading spaces.
    for needle in (f"**ID:** {expected.identifier}", expected.title):
        log = _git_for_ledger(
            root, "log", "--format=%H", "-S", needle, "HEAD", "--", relative,
        )
        if log.returncode != 0:
            raise LedgerError(
                f"could not read the history of {relative} to prove "
                f"{expected.identifier} was never committed: "
                f"{_git_failure_detail(log)}; the claim is kept"
            )
        commits += [commit for commit in log.stdout.split() if commit not in commits]
    for commit in commits:
        blob = _git_for_ledger(root, "show", f"{commit}:{relative}")
        if blob.returncode != 0:
            raise LedgerError(
                f"could not read {relative} at {commit} to prove "
                f"{expected.identifier} was never committed: "
                f"{_git_failure_detail(blob)}; the claim is kept"
            )
        findings, _problems, _vocabulary = parse(ledger, text=blob.stdout)
        earlier = next((f for f in findings if f.id == expected.identifier), None)
        if earlier is not None and _head_partly_holds(expected, earlier, findings):
            return False
    return True


def _renumber_provisional_collisions(
    ctx: CommandContext,
    claim: Path,
    ledger: Path,
    intent: InboxClaimIntent,
    expectations: Mapping[str, tuple[Path, FindingExpectation]],
    head_findings: Collection[Finding],
) -> InboxClaimIntent:
    """Move a never-committed claim off a provisional id another checkout committed.

    Each checkout's merge hands out ids before its commit lands. When another
    checkout reaches HEAD first with a different finding under the same id, the
    claimed filing is still unwritten, so it takes the next free id for its
    date and waits for the next merge. Hand-chosen ids, content conflicts, a
    filing some commit already held under that id, and a caller without the
    clone-wide id fence keep the refusal. Returns the intent that is now durable.
    """
    head_by_id = {finding.id: finding for finding in head_findings}
    collided: dict[Path, set[str]] = {}
    for key, (path, expected) in expectations.items():
        head = head_by_id.get(expected.identifier)
        if (
            head is None
            or expected.identifier in (intent.fixed or ())
            or _head_partly_holds(expected, head, head_findings)
            or not _claim_never_committed_under(ctx.workspace.root, ledger, expected)
        ):
            continue
        collided.setdefault(path, set()).add(key)
    if not collided:
        return intent
    root = _active_clone_allocation_root(ctx, ledger)
    if root is None:
        return intent

    taken = _clone_allocation_ids(root, ledger, own_claim=claim)
    taken |= set(head_by_id) | set(intent.ids)
    for record in intent.receipts.values():
        taken.add(cast(dict[str, str], record)["id"])
    for path in intent.claimed:
        taken |= header_ids(path.read_text(encoding="utf-8"))

    receipt_ids = dict(intent.receipts)
    provisional_ids = None if intent.provisional_ids is None else dict(intent.provisional_ids)
    renamed: dict[str, str] = {}
    rewrites: list[tuple[Path, str, str]] = []
    for path, keys in collided.items():
        text = path.read_text(encoding="utf-8")
        lines, headers, _orphans = _unfenced_header_matches(text)
        pending_lines = list(lines)
        for index, (_heading, line_index, match) in enumerate(headers):
            key = path.name if len(headers) == 1 else f"{path.name}#{index}"
            if key not in keys:
                continue
            record = cast(dict[str, str], receipt_ids[key])
            old = record["id"]
            new = _next_high_water_id("f", old.split("-")[1], taken)
            receipt_ids[key] = {**record, "id": new}
            renamed[old] = new
            if provisional_ids is not None:
                provisional_ids[path.name] = provisional_ids.get(path.name, set()) | {new}
            if match.group("id") == old:
                pending_lines[line_index] = lines[line_index].replace(old, PENDING_ID, 1)
                lines[line_index] = lines[line_index].replace(old, new, 1)
        suffix = "\n" if text.endswith("\n") else ""
        rewrites.append(
            (path, "\n".join(pending_lines) + suffix, "\n".join(lines) + suffix)
        )
    renumbered = replace(
        intent,
        ids=sorted({renamed.get(identifier, identifier) for identifier in intent.ids}),
        receipt_ids=receipt_ids,
        provisional_ids=provisional_ids,
    )

    # Every step leaves a state the next run accepts: a placeholder file is read
    # under its recorded id, so the file goes pending, the intent moves, then the
    # file takes the new id.
    for path, pending_text, _final in rewrites:
        _atomic_write(path, pending_text, durable_directory=True)
    _save_claim_intent(ctx, claim, renumbered)
    for path, _pending, final_text in rewrites:
        _atomic_write(path, final_text, durable_directory=True)
    # Silent on purpose: the drain accepts a replayable finalize-claims only with
    # empty stderr, and the next merge prints the id it finally allocates.
    return renumbered


def _reconcile_inbox_claim(
    ctx: CommandContext,
    claim: Path, inbox: Path, ledger: Path, decisions: Path
) -> Reconciliation:
    """Classify and, once safe, finalise a prepared findings claim."""
    intent = _read_inbox_claim_intent(claim)
    if intent is None:
        return Reconciliation([], {}, set(), False)
    intent = _recover_inbox_quarantines(ctx, claim, inbox, intent)
    if intent.phase != "prepared":
        raise LedgerError(
            f"claim intent {_claim_intent_path(claim)} has phase {intent.phase!r}; "
            "the claim is kept — inspect it by hand"
        )
    fixed = intent.fixed
    if intent.receipt_ids is None or fixed is None or any(
        not isinstance(record, dict) for record in intent.receipts.values()
    ):
        raise LedgerError(
            f"claim intent {_claim_intent_path(claim)} predates deferred finalisation; "
            "finish it with env -u FINDINGS_CLAIM_FINALIZE "
            "FINDINGS_LEDGER_COMMIT=0 findings.py merge-inbox (today's recovery), "
            "or inspect it by hand"
        )

    receipt_names = {
        key: record.get("receipt", f"{key}.json")
        for key, record in intent.receipts.items()
        if isinstance(record, dict)
    }
    if _claim_repeated_id(claim, intent) is not None or intent.refused:
        # A refusal, or repeated ids the writer could never validate, proves
        # the batch unwritten. Adopt the files as corrected, not as recorded.
        provisional_ids = intent.provisional_ids
        if provisional_ids is None:
            provisional_ids = {}
            for record in intent.receipts.values():
                assert isinstance(record, dict)
                ids = provisional_ids.setdefault(record["published"], set())
                if record["id"] not in fixed:
                    ids.add(record["id"])
        if not intent.claimed:
            release_spool(ctx, claim, inbox, [], publish_locked=True)
        return Reconciliation(
            list(intent.claimed), receipt_names, fixed, not claim.exists(),
            refused=True, provisional_ids=provisional_ids,
        )

    entry_expectations = _claim_entry_expectations(ctx, claim, ledger, intent)
    working = _read_snapshot(ctx, ledger)
    working_text, working_findings = working.text, working.parsed[0]
    head = _valid_head_findings(ctx.workspace.root, ledger, decisions)
    head_findings = head.parsed[0]

    renumbered = _renumber_provisional_collisions(
        ctx, claim, ledger, intent, entry_expectations, head_findings
    )
    if renumbered is not intent:
        intent = renumbered
        entry_expectations = _claim_entry_expectations(ctx, claim, ledger, intent)

    head_by_id = {finding.id: finding for finding in head_findings}
    working_by_id = {finding.id: finding for finding in working_findings}
    path_by_id: dict[str, Path] = {}
    for filing_key, (path, expected) in entry_expectations.items():
        if filing_key not in intent.receipts:
            raise LedgerError(
                f"{path} in {claim} holds entries its intent does not record; the "
                "claim is kept — inspect it by hand"
            )
        path_by_id.setdefault(expected.identifier, path)

    def classify(
        expected_object: object, _head_text: str | None, _working: str
    ) -> str:
        # The parsed expectation maps above are the source of truth for this callback.
        expected = cast(FindingExpectation, expected_object)
        head = head_by_id.get(expected.identifier)
        working_finding = working_by_id.get(expected.identifier)
        path = path_by_id[expected.identifier]
        if head is not None:
            if not _finding_identity_preserved(expected, head):
                raise LedgerError(
                    f"entry {expected.identifier} in HEAD is not the claimed filing "
                    f"{path.name}; the claim is kept — inspect it by hand"
                )
            return "present"
        if working_finding is not None:
            if not _finding_identity_preserved(expected, working_finding):
                raise LedgerError(
                    f"entry {expected.identifier} in the working ledger is not the "
                    f"claimed filing {path.name}; the claim is kept — inspect it by hand"
                )
            return "waiting"
        return "absent"

    def finish_present(keys: Collection[str]) -> None:
        ledger_regions = {
            identifier: (leading, body)
            for identifier, leading, body in _entry_line_regions(head.text)
        }
        present_paths = {entry_expectations[key][0] for key in keys}

        def entry_id(
            name: str, index: int, count: int, _expected: FindingExpectation
        ) -> str:
            key = name if count == 1 else f"{name}#{index}"
            record = intent.receipts[key]
            assert isinstance(record, dict)
            return record["id"]

        for path in intent.claimed:
            if path not in present_paths:
                continue
            if not _claimed_file_content_proven(
                path, head, head_by_id, ledger_regions, entry_id
            ):
                raise LedgerError(
                    f"{path} in {claim} holds text HEAD does not prove; "
                    "the claim is kept — inspect it by hand"
                )
        _write_merged_receipts(
            inbox,
            _receipt_records_from_intent(claim, intent.receipts, keys=keys),
        )

    def without(keys: Collection[str]) -> InboxClaimIntent:
        kept = {key: record for key, record in intent.receipts.items() if key not in keys}
        settled = {entry_expectations[key][1].identifier for key in keys}
        # A file's entries all share one durability state.
        settled_names = {entry_expectations[key][0].name for key in keys}
        return replace(
            intent,
            ids=sorted(set(intent.ids) - settled),
            receipt_ids=kept or None,
            provisional_ids=_kept_claim_provisional_ids(
                intent, {path.name for path in intent.claimed} - settled_names
            ),
        )

    decisions_hint = f" [{decisions}]" if decisions.exists() else ""
    outcome = _reconcile_prepared_claim(
        ctx,
        claim,
        inbox,
        intent,
        head,
        working_text,
        records=entry_expectations,
        classify=classify,
        finish_present=finish_present,
        without=without,
        waiting_message=lambda _path, _key: (
            f"a merged batch in {claim} is not durable yet (the entries are in "
            f"the working ledger but not in HEAD); commit it first: git commit -- "
            f"{ledger}{decisions_hint}"
        ),
        missing_message=lambda path, _key: (
            f"recorded filing {path.name} is missing from {claim}; the claim is "
            "kept — if its receipt reads merged and HEAD holds that filing, "
            "remove the record by hand, otherwise restore the file"
        ),
    )
    return replace(
        outcome,
        receipt_names=receipt_names,
        fixed=fixed,
        provisional_ids=(intent.provisional_ids or {}) if outcome.absent else {},
    )


def _settle_pending_ledger_dirt(ctx: CommandContext, intent: LedgerCommitIntent) -> None:
    """Commit valid pending ledger dirt before a deferred consumer mutation."""
    # A hook can hide dirty allocations even when it restores them and fails.
    # Fence the whole settlement before taking either per-ledger lock. The
    # caller's later merge acquisition is sequential, after this scope exits.
    with _id_allocation_fence(ctx, intent.findings):
        _settle_pending_ledger_dirt_clone_locked(ctx, intent)


def _settle_pending_ledger_dirt_clone_locked(
    ctx: CommandContext, intent: LedgerCommitIntent
) -> None:
    findings = _canonical_ledger_path(intent.findings)
    decisions = _canonical_ledger_path(intent.decisions)
    locks = (ledger_lock_path(decisions), ledger_lock_path(findings))
    acquired_locks: list[Path] = []
    try:
        for lock in locks:
            acquired, waited_seconds = _acquire_command_lock(
                ctx, lock, LEDGER_LOCK_WAIT_SECONDS
            )
            if not acquired:
                raise LedgerError(
                    _ledger_lock_busy_message(lock, waited_seconds)
                )
            acquired_locks.append(lock)

        root = ctx.workspace.root.resolve()
        dirty_paths: list[Path] = []
        for path in (findings, decisions):
            if path == decisions and not path.exists():
                continue
            relative = _repo_relative(path, root)
            result = _git_for_ledger(root, "diff", "--quiet", "HEAD", "--", relative)
            if result.returncode == 0:
                continue
            if result.returncode == 1:
                dirty_paths.append(path)
                continue
            raise LedgerError(
                f"pending ledger dirt could not be inspected ({_git_failure_detail(result)})"
            )
        if not dirty_paths:
            return

        valid, detail = _validate_ledger_paths(ctx, findings, decisions)
        if not valid:
            raise LedgerError(
                f"pending ledger dirt does not validate ({detail}); repair it before merging"
            )

        findings_bytes = _read_ledger_bytes(ctx, findings) if findings in dirty_paths else None
        decisions_bytes = _read_ledger_bytes(ctx, decisions) if decisions in dirty_paths else None
        if findings_bytes is not None:
            # Judge the exact bytes the commit carries while both ledgers are
            # locked, so a Controller regeneration cannot slip in afterward.
            _refuse_controller_export(
                findings,
                _controller_export_head(findings_bytes),
                "a deferred ledger commit",
            )
        primary = findings if findings in dirty_paths else decisions
        companion = (
            decisions if findings in dirty_paths and decisions in dirty_paths else None
        )
        settle_intent = LedgerCommitIntent(
            command=intent.command,
            ledger=primary,
            findings=findings,
            decisions=decisions,
            subject=f"docs(findings): commit pending ledger dirt before {intent.command}",
            postcondition=_ledger_bytes_postcondition(findings_bytes, decisions_bytes),
            replaced=True,
            written_bytes=findings_bytes if findings_bytes is not None else decisions_bytes,
            companion=companion,
            companion_bytes=decisions_bytes if companion is not None else None,
        )
        result = _attempt_ledger_commit(ctx, settle_intent, lock_held=True)
        if not result.durable:
            paths = " ".join(str(path) for path in dirty_paths)
            if _ledger_guard_refusal(result.cause):
                raise LedgerReadRefused(f"{result.cause}. {_rollback_remedy(primary)}")
            if result.durable_head:
                raise LedgerError(
                    f"pending ledger dirt produced durable commit {result.durable_head} "
                    f"but verification failed ({result.cause}); inspect git log for "
                    f"{paths}"
                )
            raise LedgerError(
                f"pending ledger dirt could not be committed ({result.cause}); check git "
                f"status and git log, then commit it: git commit -- {paths}"
            )
    finally:
        for lock in reversed(acquired_locks):
            _release_command_lock_now(ctx, lock)


def _answers_legacy_intent_message(
    claim: Path, answers: Path, ledger: Path, mode: str
) -> str:
    basis = (
        "as committed in HEAD, after committing any pending ledger changes"
        if mode == "deferred"
        else f"in the working {ledger}"
    )
    return (
        f"answers claim intent {_claim_intent_path(claim)} was written before answer "
        "effects were recorded, so no answer in it can be judged automatically; "
        f"for each answer file in {claim} compare its entry {basis} with the complete "
        "effect the answer grammar in references/findings-ledger-contract.md "
        "prescribes (the blocker transition and every evidence line of the Decision "
        "made bullet): delete the file only if the entry holds that "
        "complete effect exactly once; move it back to "
        f"{answers} only if the entry holds none of it (still parked on its blocker, "
        "no copy of any evidence line); repair every other state by hand first; every "
        "id in the intent's ids must be accounted for — an id with no answer file in "
        f"{claim} needs its answer restored or its entry resolved by hand; only then "
        f"remove {claim}"
    )


def _reconcile_answers_claim(
    ctx: CommandContext,
    claim: Path,
    answers: Path,
    ledger: Path,
    decisions: Path,
    mode: str,
) -> Reconciliation:
    """Classify a prepared answers claim by its recorded effect."""
    intent = _read_answers_claim_intent(claim)
    if intent is None:
        return Reconciliation([], {}, set(), False)
    if intent.files is None:
        raise LedgerError(_answers_legacy_intent_message(claim, answers, ledger, mode))
    intent = _quarantine_claim_files(ctx, claim, answers, intent)

    def standing_records() -> dict[str, tuple[Path, dict[str, object]]]:
        return {
            name: (claim / name, record)
            for name, record in (intent.files or {}).items()
            if name not in intent.quarantined
        }

    records = standing_records()
    working_text = _read_ledger_text(ctx, ledger)
    # Every later ``records`` is a subset of these, so one parse per ledger text
    # serves every answer, however the quarantine narrows the batch.
    answered_ids = {
        cast(str, record["id"])
        for _path, record in records.values()
    }

    @functools.cache
    def parsed(text: str) -> AnswerLedger:
        return _answer_ledger(text, answered_ids)

    def quarantine_stale(head_text: str | None) -> None:
        nonlocal intent, records
        stale_names: set[str] = set()
        for name, (_path, record) in records.items():
            working_state = _answer_effect_state(parsed(working_text), record)
            if head_text is None:
                if working_state == "stale":
                    stale_names.add(name)
                continue

            head_state = _answer_effect_state(parsed(head_text), record)
            if head_state == "complete":
                continue
            if head_state not in {"untouched", "stale"} or working_state not in {
                "complete",
                "untouched",
                "stale",
            }:
                continue
            if head_state == "stale" or working_state == "stale":
                stale_names.add(name)

        if not stale_names:
            return
        intent = replace(
            intent,
            quarantined={**intent.quarantined, **dict.fromkeys(stale_names, "stale")},
        )
        _save_claim_intent(ctx, claim, intent)
        intent = _quarantine_claim_files(ctx, claim, answers, intent)
        records = standing_records()

    def missing(path: Path, name: str) -> str:
        if (answers / name).exists():
            return (
                f"recorded answer {name} is missing from {claim} but present in "
                f"{answers}: a replay was interrupted — move the remaining files of "
                f"{claim} back to {answers}, remove {claim}, then re-run apply-answers"
            )
        return (
            f"recorded answer {name} is missing from {claim}; restore it from "
            f"{answers} history or inspect {ledger} by hand"
        )

    if mode != "deferred":
        quarantine_stale(None)
        claimed_by_name = {path.name: path for path in intent.claimed}
        for name, (path, _record) in records.items():
            if path not in intent.claimed:
                raise LedgerError(missing(path, name))

        states: dict[str, str] = {}
        for name, (_path, record) in records.items():
            state = _answer_effect_state(parsed(working_text), record)
            states[name] = state
            if state not in {"complete", "untouched"}:
                identifier = cast(str, record["id"])
                raise LedgerError(
                    f"answer {name} for {identifier} is {state} in the working "
                    "ledger; the claim is kept — inspect the entry and the answer "
                    "by hand"
                )

        every_claimed_recorded = all(
            name in records for name in claimed_by_name
        )
        if every_claimed_recorded and all(
            state == "complete" for state in states.values()
        ):
            for path in intent.claimed:
                path.unlink(missing_ok=True)
            release_spool(ctx, claim, answers, [], publish_locked=True)
            return Reconciliation([], {}, set(), not claim.exists())
        return Reconciliation([], {}, set(), False, replay=True)

    def classify(record_object: object, head_text: str | None, working: str) -> str:
        record = cast(dict[str, object], record_object)
        identifier = cast(str, record["id"])
        if head_text is not None:
            head_state = _answer_effect_state(parsed(head_text), record)
            if head_state == "complete":
                return "present"
            if head_state != "untouched":
                raise KeptAnswersClaimError(claim, intent.ids)
        working_state = _answer_effect_state(parsed(working), record)
        if working_state == "complete":
            return "waiting" if head_text is not None else "present"
        if working_state == "untouched":
            return "absent"
        name = next(name for name, value in records.items() if value[1] is record)
        raise LedgerError(
            f"answer {name} for {identifier} is {working_state} in the working ledger; "
            "the claim is kept — inspect the entry and the answer by hand"
        )

    def waiting(_path: Path, _name: str) -> str:
        return (
            f"an applied answer batch in {claim} is not durable yet (the answers are "
            f"in the working ledger but not in HEAD); commit it first: git commit -- "
            f"{ledger}"
        )

    def without(names: Collection[str]) -> AnswersClaimIntent:
        settled = {cast(str, records[name][1]["id"]) for name in names}
        return replace(
            intent,
            ids=sorted(set(intent.ids) - settled),
            files={
                name: record
                for name, record in (intent.files or {}).items()
                if name not in names
            },
        )

    def run(head: LedgerSnapshot | None) -> Reconciliation:
        return _reconcile_prepared_claim(
            ctx,
            claim,
            answers,
            intent,
            head,
            working_text,
            records=records,
            classify=classify,
            finish_present=lambda _keys: None,
            without=without,
            waiting_message=waiting,
            missing_message=missing,
        )

    if mode == "deferred":
        head = _valid_head_findings(ctx.workspace.root, ledger, decisions)
        quarantine_stale(head.text)
        return run(head)
    return run(None)


def _unreconciled_outcome(
    claim: Path, intent: InboxClaimIntent | AnswersClaimIntent | None
) -> str | None:
    """The outcome that settles a claim without reconciling it, if there is one."""
    if intent is None:
        if claim.exists():
            raise LedgerError(
                f"claim {claim} has no durable intent; remove it by hand before "
                "finalizing"
            )
        return FINALIZE_OUTCOME_NONE
    if intent.phase == "claimed":
        return FINALIZE_OUTCOME_REPLAY
    return None


def _reconciled_outcome(claim: Path, reconciliation: Reconciliation) -> str:
    if reconciliation.released:
        return FINALIZE_OUTCOME_FINALIZED
    if reconciliation.replay:
        return FINALIZE_OUTCOME_REPLAY
    if not reconciliation.absent and not list(claim.glob("*.md")):
        return FINALIZE_OUTCOME_CLEANUP_FAILED
    return FINALIZE_OUTCOME_REPLAY


def _finalize_inbox_claim_locked(
    ctx: CommandContext,
    claim: Path,
    inbox: Path,
    ledger: Path,
    decisions: Path,
    mode: str,
) -> str:
    if mode == "deferred":
        _require_deferred_ledger_tracked(ctx.workspace.root, ledger)
    intent = _read_inbox_claim_intent(claim, strict=mode == "deferred")
    settled = _unreconciled_outcome(claim, intent)
    if settled is not None:
        return settled
    if mode == "deferred":
        return _reconciled_outcome(
            claim, _reconcile_inbox_claim(ctx, claim, inbox, ledger, decisions)
        )

    try:
        ledger_now = _read_snapshot(ctx, ledger)
    except (OSError, UnicodeError) as exc:
        raise LedgerError(f"could not read ledger {ledger} while finalising {claim}: {exc}") from exc
    assert intent is not None
    if not intent.ids or not set(intent.ids) <= header_ids(ledger_now.text):
        return FINALIZE_OUTCOME_REPLAY
    records = _claim_release_records(
        claim, inbox, list(intent.claimed), intent.receipt_ids, intent.ids,
    )
    if not _immediate_claim_content_proven(claim, ledger_now, intent):
        return FINALIZE_OUTCOME_REPLAY
    _complete_claim(
        ctx,
        claim,
        inbox,
        list(intent.claimed),
        records,
        publish_locked=True,
    )
    if claim.exists():
        return FINALIZE_OUTCOME_CLEANUP_FAILED
    return FINALIZE_OUTCOME_FINALIZED


def _finalize_answers_claim_locked(
    ctx: CommandContext,
    claim: Path,
    answers: Path,
    ledger: Path,
    decisions: Path,
    mode: str,
) -> str:
    if mode == "deferred":
        _require_deferred_ledger_tracked(ctx.workspace.root, ledger)
    intent = _read_answers_claim_intent(claim, strict=mode == "deferred")
    settled = _unreconciled_outcome(claim, intent)
    if settled is not None:
        return settled
    return _reconciled_outcome(
        claim, _reconcile_answers_claim(ctx, claim, answers, ledger, decisions, mode)
    )


def _finalize_claim(
    ctx: CommandContext,
    claim: Path,
    spool: Path,
    ledger: Path,
    decisions: Path,
    mode: str,
    locked_finalizer: Callable[[CommandContext, Path, Path, Path, Path, str], str],
) -> str:
    """Finalise one claim while holding the canonical ledger/publish lock order."""
    ledger = _canonical_ledger_path(ledger)
    decisions = _canonical_ledger_path(decisions)
    lock = ledger_lock_path(ledger)
    try:
        acquired, waited_seconds = _acquire_command_lock(ctx, lock)
    except (LedgerError, OSError) as exc:
        return f"busy: {exc}"
    if not acquired:
        return f"busy: ledger lock {lock} remained busy after {waited_seconds:.2f}s"
    try:
        with _publish_lock(publish_lock_path(spool)):
            return locked_finalizer(ctx, claim, spool, ledger, decisions, mode)
    finally:
        _release_command_lock(ctx, lock)


def cmd_finalize_claims(ctx: CommandContext, args: argparse.Namespace) -> int:
    """Release only claims whose entries are proven in HEAD."""
    inbox_claim = args.inbox.with_name(f"{args.inbox.name}.claim")
    answers_claim = args.answers.with_name(f"{args.answers.name}.claim")
    try:
        args.ledger = _canonical_ledger_path(args.ledger)
        decisions = _args_decisions(args)
        args.decisions = decisions
        mode = _claim_finalisation_mode(ctx, args.ledger, merge_without_intent=False)
        if mode == "deferred":
            _deferred_preconditions(ctx, args.ledger, decisions)
    except LedgerReadRefused:
        raise
    except LedgerError as exc:
        print(f"FAIL {exc}", file=sys.stderr)
        return 1

    if mode != "deferred":
        return _finalize_claims_clone_locked(ctx, args, mode, inbox_claim, answers_claim)
    # A deferred inbox claim may need a fresh id (see
    # _renumber_provisional_collisions); the fence precedes the ledger lock.
    try:
        with _id_allocation_fence(ctx, args.ledger):
            return _finalize_claims_clone_locked(ctx, args, mode, inbox_claim, answers_claim)
    except LedgerReadRefused:
        raise
    except LedgerError as exc:
        print(f"FAIL {exc}", file=sys.stderr)
        return 1


def _finalize_claims_clone_locked(
    ctx: CommandContext,
    args: argparse.Namespace, mode: str, inbox_claim: Path, answers_claim: Path
) -> int:
    decisions = args.decisions
    lock = ledger_lock_path(args.ledger)
    try:
        acquired, waited_seconds = _acquire_command_lock(ctx, lock)
    except (LedgerError, OSError) as exc:
        print(f"FAIL {exc}", file=sys.stderr)
        return 1
    if not acquired:
        return _report_ledger_lock_busy(lock, waited_seconds)
    outcomes: list[tuple[Path, str | None]] = []
    manual_repair_ids: dict[Path, tuple[str, ...]] = {}
    try:
        if mode == "immediate":
            try:
                original = _read_ledger_text(ctx, args.ledger)
                issues = _validate_text(original, args.ledger)
            except (OSError, UnicodeError) as exc:
                print(
                    f"FAIL could not read ledger {args.ledger}: {exc}",
                    file=sys.stderr,
                )
                return 1
            if issues:
                print(
                    f"FAIL the working ledger does not validate: {'; '.join(issues)}",
                    file=sys.stderr,
                )
                return 1
        for claim, spool, finalizer in (
            (
                inbox_claim,
                args.inbox,
                _finalize_inbox_claim_locked,
            ),
            (
                answers_claim,
                args.answers,
                _finalize_answers_claim_locked,
            ),
        ):
            try:
                with _publish_lock(publish_lock_path(spool)):
                    outcome = finalizer(
                        ctx, claim, spool, args.ledger, decisions, mode
                    )
            except KeptAnswersClaimError as exc:
                try:
                    with _publish_lock(publish_lock_path(args.answers)):
                        _mark_answers_claim_manual_repair(ctx, claim, exc.ids)
                except LedgerReadRefused:
                    raise
                except (LedgerError, OSError, UnicodeError) as mark_exc:
                    print(
                        f"FAIL {claim}: could not record manual-repair state: "
                        f"{mark_exc}",
                        file=sys.stderr,
                    )
                    outcomes.append((claim, None))
                    continue
                else:
                    outcomes.append((claim, FINALIZE_OUTCOME_MANUAL_REPAIR))
                    manual_repair_ids[claim] = exc.ids
                    continue
            except LedgerReadRefused:
                raise
            except (LedgerError, OSError, UnicodeError) as exc:
                print(f"FAIL {claim}: {exc}", file=sys.stderr)
                outcomes.append((claim, None))
                continue
            outcomes.append((claim, outcome))
    finally:
        _release_command_lock(ctx, lock)

    return_code = 0
    kept_for_manual_repair = False
    nonbenign_failure = False
    for claim, outcome in outcomes:
        if outcome is None:
            return_code = 1
            nonbenign_failure = True
        elif outcome == FINALIZE_OUTCOME_NONE:
            print(f"none {claim}")
        elif outcome == FINALIZE_OUTCOME_FINALIZED:
            print(f"finalized {claim}")
        elif outcome == FINALIZE_OUTCOME_CLEANUP_FAILED:
            print(f"cleanup failed {claim}: remove it by hand")
            return_code = 1
            nonbenign_failure = True
        elif outcome == FINALIZE_OUTCOME_MANUAL_REPAIR:
            print(
                f"kept {claim} for manual repair: "
                f"{','.join(manual_repair_ids[claim])}"
            )
            kept_for_manual_repair = True
        else:
            # `merge` (not `merge-inbox`) is a record token the drain supervisor
            # parses; renaming it is a running-drain contract change.
            next_command = "apply-answers" if claim == answers_claim else "merge"
            print(f"will be replayed by the next {next_command} {claim}")
            return_code = 1
    return (
        MANUAL_REPAIR_RETURN_CODE
        if kept_for_manual_repair and not nonbenign_failure
        else return_code
    )


# ==== src/findings/intake.py: Staged intake files, their publication, recovery and cleanup.

INTAKE_RECOVERY_GRACE_SECONDS = 3600.0
# One retry covers a concurrent merge removing the emptied intake directory.
INTAKE_STAGING_ATTEMPTS = 2


def _decode_entry_bytes(raw: bytes, *, errors: str = "strict") -> str:
    """Decode entry bytes with the universal newlines used by `Path.read_text`."""
    return raw.decode("utf-8", errors=errors).replace("\r\n", "\n").replace("\r", "\n")


def intake_directory(inbox: Path) -> Path:
    return inbox / "intake"


def _intake_filing_token(path: Path) -> str | None:
    match = re.search(r"-again-(.+)\.md$", path.name)
    return match[1] if match is not None else None


_IntakeNameOrder = NamedTuple("_IntakeNameOrder", [("family", str), ("order", tuple[int, int, str])])


def _intake_name_order(path: Path) -> _IntakeNameOrder:
    """Parse <family>[.r<N>-<unique>][-again-<token>].md into family and
    order (revision, timestamp_ns or 0, name).
    """
    token = _intake_filing_token(path)
    stem = path.name[:-3]
    if token is not None:
        stem = stem[:-(len(token) + len("-again-"))]
    revision = re.fullmatch(r"(.+)\.r(\d+)-\d+-(\d+)-\d+", stem)
    if revision is not None and int(revision[2]) >= 2:
        return _IntakeNameOrder(revision[1], (int(revision[2]), int(revision[3]), path.name))
    unique = re.search(r"-\d+-(\d+)-\d+$", stem)
    return _IntakeNameOrder(stem, (1, int(unique[1]) if unique is not None else 0, path.name))


def _intake_family_members(source: Path) -> list[Path]:
    family, _order = _intake_name_order(source)
    try:
        paths = list(source.parent.iterdir())
    except FileNotFoundError:
        return []
    return sorted(
        (path for path in paths
         if not path.name.startswith(".") and path.suffix == ".md"
         and not path.is_symlink() and path.is_file()
         and _intake_name_order(path).family == family),
        key=lambda path: _intake_name_order(path).order,
    )


def _make_intake_directory(inbox: Path) -> Path:
    for directory in (inbox, intake_directory(inbox)):
        existed = directory.exists()
        directory.mkdir(parents=True, exist_ok=True)
        if not existed:
            _fsync_directory(directory.parent)
    return intake_directory(inbox)


def _stage_intake(
    inbox: Path, raw: bytes, *, filing_token: str | None = None,
    replaces: Path | None = None,
) -> Path:
    """Persist bytes before validation; an unsuccessful write never removes bytes."""
    suffix = f"-again-{filing_token}" if filing_token is not None else ""
    name = f"{_publish_stamp()}-{_unique_suffix()}{suffix}.md"
    for attempt in range(INTAKE_STAGING_ATTEMPTS):
        renamed = False
        try:
            directory = _make_intake_directory(inbox)
            staged = directory / name
            temporary = directory / f".{name}.tmp-{_unique_suffix()}"
            with temporary.open("xb") as handle:
                handle.write(raw)
                handle.flush()
                os.fsync(handle.fileno())
            if replaces is None:
                os.replace(temporary, staged)
                renamed = True
                _fsync_directory(directory)
            else:
                try:
                    with _publish_lock(publish_lock_path(inbox)):
                        if replaces.is_symlink() or not replaces.is_file():
                            raise LedgerError(
                                f"{replaces} is no longer in the intake (filed, recovered "
                                "or replaced by a concurrent merge or filing); nothing was staged"
                            )
                        members = _intake_family_members(replaces)
                        family, _order = _intake_name_order(replaces)
                        revision, _ns, _name = max(_intake_name_order(p).order for p in members)
                        staged = directory / f"{family}.r{revision + 1}-{_unique_suffix()}{suffix}.md"
                        os.replace(temporary, staged)
                        renamed = True
                        _fsync_directory(directory)
                except LedgerError as exc:
                    exc.staging_temporary = temporary
                    raise
            return staged
        except OSError as exc:
            if renamed:
                if exc.errno == errno.ENOENT:
                    return staged
                raise
            if exc.errno != errno.ENOENT or attempt == INTAKE_STAGING_ATTEMPTS - 1:
                raise
    raise AssertionError("unreachable intake staging retry")


def _filing_citation_issues(
    ctx: CommandContext,
    entry: str, ledger: LedgerSnapshot, decisions: Path
) -> list[str]:
    candidate = ledger.text.rstrip() + "\n\n" + entry + "\n"
    return _candidate_citation_issues(ctx, decisions, LedgerSnapshot(ledger.path, candidate))[0]


def _published_filing_matches(published: Path, entry: str) -> bool | None:
    """The one verifier of a published filing against its entry digest.

    Return None for an absent path, True or False for a digest match or mismatch,
    and refuse a dangling link or any other read error.
    """
    try:
        return _sha256_bytes(published.read_bytes()) == _sha256_text(entry)
    except FileNotFoundError as exc:
        if _entry_state(published) != _ENTRY_BROKEN:
            return None
        raise LedgerError(f"could not read published filing {published}: {exc}") from exc
    except OSError as exc:
        raise LedgerError(f"could not read published filing {published}: {exc}") from exc


def _publish_filing(inbox: Path, entry: str, *, filing_token: str | None = None) -> Path:
    """Publish under the caller's publish lock through the durable receipt protocol."""
    receipt_path = _receipt_path(inbox, entry, filing_token=filing_token)
    receipt = _read_receipt(receipt_path)
    new_receipt = receipt is None
    if receipt is not None and receipt["state"] in {"merged", "quarantined"}:
        raise LedgerError(
            f"this entry was already filed according to {receipt_path}. "
            "Use --again to file it deliberately."
        )
    if receipt is None:
        receipt = {
            "state": "publishing",
            "published": f"{_publish_stamp()}-{_unique_suffix()}.md",
        }
    published_name = receipt["published"]
    published = inbox / published_name
    claimed = inbox.with_name(f"{inbox.name}.claim") / published_name
    match = _published_filing_matches(published, entry)
    in_inbox, in_claim = match is not None, claimed.exists()
    if not new_receipt and in_inbox and in_claim:
        raise LedgerError(
            f"filing receipt {receipt_path} names {published_name}, "
            "which exists in both the inbox and claim. Use --again to file deliberately."
        )
    if not new_receipt and match is False:
        raise LedgerError(
            f"filing receipt {receipt_path} names {published_name}, "
            "but the inbox content does not match this entry. "
            "Use --again to file deliberately."
        )
    state = receipt["state"]
    if not new_receipt and state == "published" and not in_inbox and not in_claim:
        detail = (
            f"it was filed as {receipt['id']}" if "id" in receipt
            else "the allocated id was not recorded"
        )
        raise LedgerError(
            f"this entry was already filed according to {receipt_path}; {detail}. "
            "Use --again to file it deliberately."
        )
    needs_link = new_receipt or (state == "publishing" and not in_inbox and not in_claim)
    if needs_link:
        inbox.mkdir(parents=True, exist_ok=True)
        recorded_part = receipt.get("part")
        part = inbox / recorded_part if recorded_part is not None else None
        if part is not None and part.exists():
            if part.read_text(encoding="utf-8") != entry:
                raise LedgerError(
                    f"filing receipt {receipt_path} names part {part.name}, "
                    "but its content does not match this entry"
                )
        else:
            part = inbox / f".{_publish_stamp()}-{_unique_suffix()}.part"
            receipt["part"] = part.name
            _write_receipt(
                receipt_path,
                {"state": "publishing", "published": published_name, "part": part.name},
            )
            _atomic_write(part, entry)

        def candidate_for(attempt: int) -> Path:
            if attempt == 0:
                return inbox / published_name
            return inbox / f"{_publish_stamp()}-{_unique_suffix()}.md"

        def record_publishing(candidate: Path) -> None:
            nonlocal published_name
            published_name = candidate.name
            _record_publishing(receipt_path, receipt, candidate)

        published = _link_with_retries(part, candidate_for, record_publishing)
        _fsync_directory(inbox)
        _write_receipt(receipt_path, _published_receipt_record(published.name, receipt))
        try:
            part.unlink(missing_ok=True)
        except OSError as exc:
            print(
                f"WARN published {published}; "
                f"could not remove part {part}: {exc}", file=sys.stderr
            )
    elif state == "publishing":
        _fsync_directory(inbox)
        _write_receipt(receipt_path, _published_receipt_record(published_name, receipt))
    return published


def _remove_published_intake(
    path: Path, published: Path, *, replaced: bool = False
) -> bool:
    try:
        path.unlink(missing_ok=True)
    except OSError as exc:
        if replaced:
            print(
                f"WARN published {published}; "
                f"could not remove replaced {path}: {exc} — the next merge clears it",
                file=sys.stderr,
            )
        else:
            print(
                f"WARN published {published}; "
                f"could not remove {path}: {exc} — the next merge clears it", file=sys.stderr
            )
        return False
    return True


def _complete_intake_filing(source: Path, published: Path) -> None:
    try:
        members = _intake_family_members(source)
    except OSError as exc:
        print(
            f"WARN published {published}; could not list the intake family of "
            f"{source}: {exc} — the next merge clears it", file=sys.stderr,
        )
        return
    source_order = _intake_name_order(source).order
    older = [p for p in members if _intake_name_order(p).order < source_order]
    removed = True
    for path in older:
        if not _remove_published_intake(path, published, replaced=True):
            removed = False
    if removed:
        _remove_published_intake(source, published)


def _intake_covered(inbox: Path, entry: str, token: str | None = None) -> bool:
    receipt = _read_receipt(_receipt_path(inbox, entry, filing_token=token))
    if receipt is None or receipt["state"] == "publishing":
        return False
    if receipt["state"] in {"merged", "quarantined"}:
        return True
    published = inbox / receipt["published"]
    match = _published_filing_matches(published, entry)
    if match is not None:
        return match
    # A prepared claim has substituted its allocated id; its receipt is
    # still published until the ledger commit, and the claim owns the bytes.
    member = inbox.with_name(f"{inbox.name}.claim") / receipt["published"]
    if _entry_state(member) == _ENTRY_BROKEN:
        try:
            member.stat()
        except OSError as exc:
            # The OSError cause is what the intake sweep classifies as a read failure.
            raise LedgerError(
                f"could not read claimed filing {member}: {exc}"
            ) from exc
    return member.is_file()


def _intake_recovery_entry(raw: bytes, ledger: LedgerSnapshot) -> str:
    """Build a recovery identity from bytes and vocabulary, never a path or reason."""
    header = _ledger_header_text(ledger.lines, ledger.fence_states)
    vocabulary = _backticks_after_bold_label(header, VOCAB_RE) or frozenset()
    rendered = _decode_entry_bytes(raw, errors="replace")
    try:
        unfenced = _unfenced_text(rendered)
    except LedgerError:
        unfenced = ""
    own_area = re.search(r"\*\*Area:\*\*\s+([\w-]+)", unfenced)
    if own_area is not None and own_area[1] in vocabulary:
        area = own_area[1]
    else:
        tooling = TOOLING_AREAS_RE.search(header)
        slugs = re.findall(r"`([^`]+)`", tooling[1]) if tooling is not None else []
        if not slugs:
            areas = VOCAB_RE.search(header)
            slugs = re.findall(r"`([^`]+)`", areas[1]) if areas is not None else []
        area = slugs[0] if slugs else ""
    longest_run = max((len(m[0]) for m in re.finditer(r"`+", rendered)), default=0)
    fence = "`" * max(3, longest_run + 1)
    try:
        text = _decode_entry_bytes(raw)
        payload = f"{fence}\n{text}\n{fence}\n"
    except UnicodeError:
        encoded = base64.b64encode(raw).decode("ascii")
        payload = (
            f"```base64\n{encoded}\n```\n\nRendering (errors=\"replace\"):\n"
            f"{fence}\n{rendered}\n{fence}\n"
        )
    return (
        "### Recovered unfiled finding text\n\n"
        f"* **ID:** f-PENDING · **Status:** open · **Area:** {area} · "
        "**Root:** - · **Entry:** inline · **Blocked:** none\n\n"
        "* **Where:** `<inbox>/intake/`, the findings intake directory.\n"
        "* **Defect:** A session handed this text to `findings.py file` "
        "and the filing never completed.\n"
        "* **Proof:** After `related`, re-file the text as its own entry through "
        "`file -` or show it is already filed, then close this one.\n"
        "* **Found by:** findings.py merge-inbox intake sweep\n\n"
        + payload
    )


def _intake_bytes_covered(
    inbox: Path, raw: bytes, ledger: LedgerSnapshot, path: Path, token: str | None,
    *, require_valid: bool, include_recovery: bool,
) -> bool:
    """Check staged entry coverage, optionally including its recovery wrapper."""
    try:
        entry, issues = _validate_entry_text(
            _decode_entry_bytes(raw), ledger, path
        )
        if entry is not None and (not require_valid or not issues) and _intake_covered(inbox, entry, token):
            return True
    except LedgerReadRefused:
        raise
    except (LedgerError, UnicodeError) as exc:
        if isinstance(exc.__cause__, OSError):
            raise
    if include_recovery:
        recovery = _intake_recovery_entry(raw, ledger)
        wrapped, _issues = _validate_entry_text(recovery, ledger, path)
        return _intake_covered(inbox, wrapped if wrapped is not None else recovery)
    return False


def _remove_superseded_intake(
    inbox: Path, ledger: LedgerSnapshot, members: list[Path], *, resolved: bool
) -> bool:
    """Remove older intake members when covered or their latest member is resolved."""
    removed = True
    for older in members[:-1]:
        try:
            raw = older.read_bytes()
            covered = _intake_bytes_covered(
                inbox, raw, ledger, older, _intake_filing_token(older),
                require_valid=False, include_recovery=True,
            )
            if covered or resolved:
                older.unlink(missing_ok=True)
                if covered:
                    print(f"intake-cleared {older.name}")
                else:
                    print(f"intake-superseded {older.name} by {members[-1].name}")
            else:
                print(f"intake-pending {older.name}: superseded by {members[-1].name}")
        except LedgerReadRefused:
            raise
        except (OSError, LedgerError, UnicodeError) as exc:
            removed = False
            print(f"WARN intake {older.name}: {exc}", file=sys.stderr)
    return removed


def _finish_intake_family(
    inbox: Path, ledger: LedgerSnapshot, members: list[Path], outcome: str
) -> None:
    """Remove a resolved intake family and print its outcome."""
    if _remove_superseded_intake(inbox, ledger, members, resolved=True):
        members[-1].unlink(missing_ok=True)
        print(outcome)


def _sweep_intake(ctx: CommandContext, inbox: Path, ledger: Path, decisions: Path) -> None:
    """Best-effort intake recovery under both merge locks.

    Block the queue only on a ledger guard refusal.
    """
    directory = intake_directory(inbox)
    try:
        paths = sorted(directory.iterdir())
    except FileNotFoundError as exc:
        if (
            _impact_queue_enabled()
            and _entry_state(directory) == _ENTRY_BROKEN
        ):
            print(f"WARN intake {directory.name}: {exc}", file=sys.stderr)
        return
    except OSError as exc:
        print(f"WARN intake {directory.name}: {exc}", file=sys.stderr)
        return
    families: dict[str, list[Path]] = {}
    other = []
    for path in paths:
        try:
            if not stat.S_ISREG(path.lstat().st_mode):
                print(f"WARN intake {path.name}: not a regular non-symlink file", file=sys.stderr)
                continue
        except FileNotFoundError:
            continue
        except OSError as exc:
            print(f"WARN intake {path.name}: {exc}", file=sys.stderr)
            if path.name.startswith(".") or path.suffix != ".md":
                continue
        if not path.name.startswith(".") and path.suffix == ".md":
            family, _order = _intake_name_order(path)
            families.setdefault(family, []).append(path)
        else:
            other.append(path)
    groups = [sorted(members, key=lambda p: _intake_name_order(p).order)
              for members in families.values()]
    groups.extend([path] for path in other)
    snapshot: LedgerSnapshot | None = None
    for members in groups:
        path = members[-1]

        try:
            metadata = path.lstat()
            if not stat.S_ISREG(metadata.st_mode):
                print(f"WARN intake {path.name}: not a regular non-symlink file", file=sys.stderr)
                continue
            raw = path.read_bytes()
            token = _intake_filing_token(path)
            if snapshot is None:
                snapshot = _read_snapshot(ctx, ledger)
            reason = "interrupted staging"
            entry = None
            temporary = re.fullmatch(r"\.(.+\.md)\.tmp-\d+-\d+-\d+", path.name)
            if temporary is not None:
                temporary_token = _intake_filing_token(Path(temporary[1]))
                if _intake_bytes_covered(
                    inbox, raw, snapshot, path, temporary_token,
                    require_valid=True, include_recovery=False,
                ):
                    _finish_intake_family(
                        inbox, snapshot, members, f"intake-cleared {path.name}",
                    )
                    continue
            if not path.name.startswith(".") and path.suffix == ".md":
                try:
                    entry, issues = _validate_entry_text(
                        _decode_entry_bytes(raw), snapshot, path
                    )
                    if entry is not None and _intake_covered(inbox, entry, token):
                        _finish_intake_family(
                            inbox, snapshot, members, f"intake-cleared {path.name}"
                        )
                        continue
                    if not issues and entry is not None:
                        issues = _filing_citation_issues(ctx, entry, snapshot, decisions)
                        if not issues:
                            _publish_filing(inbox, entry, filing_token=token)
                            _finish_intake_family(
                                inbox, snapshot, members, f"intake-filed {path.name}",
                            )
                            continue
                    reason = issues[0] if issues else "entry cannot be filed"
                except LedgerReadRefused:
                    raise
                except (LedgerError, UnicodeError) as exc:
                    if isinstance(exc.__cause__, OSError):
                        raise
                    reason = str(exc)
            recovery = _intake_recovery_entry(raw, snapshot)
            wrapped, wrap_issues = _validate_entry_text(recovery, snapshot, path)
            if _intake_covered(inbox, wrapped if wrapped is not None else recovery):
                _finish_intake_family(
                    inbox, snapshot, members, f"intake-cleared {path.name}",
                )
                continue
            if metadata.st_mtime < time.time() - INTAKE_RECOVERY_GRACE_SECONDS:
                issues = wrap_issues
                if not issues and wrapped is not None:
                    issues = _filing_citation_issues(ctx, wrapped, snapshot, decisions)
                    if not issues:
                        _publish_filing(inbox, wrapped)
                        _finish_intake_family(
                            inbox, snapshot, members, f"intake-recovered {path.name}: {reason}",
                        )
                        continue
                reason = issues[0] if issues else reason
            print(f"intake-pending {path.name}: {reason}")
            _remove_superseded_intake(
                inbox, snapshot, members, resolved=False
            )
        except LedgerReadRefused:
            raise
        except (OSError, LedgerError, UnicodeError) as exc:
            print(f"WARN intake {path.name}: {exc}", file=sys.stderr)
    try:
        directory.rmdir()
    except FileNotFoundError:
        pass
    except OSError as exc:
        if exc.errno not in {errno.ENOTEMPTY, errno.EEXIST}:
            print(f"WARN intake {directory.name}: {exc}", file=sys.stderr)
    else:
        try:
            inbox.rmdir()
        except FileNotFoundError:
            pass
        except OSError as exc:
            if exc.errno not in {errno.ENOTEMPTY, errno.EEXIST}:
                print(f"WARN intake {directory.name}: {exc}", file=sys.stderr)


def _print_kept_intake(
    ctx: CommandContext, args: argparse.Namespace, source: Path, token: str | None
) -> None:
    global_options = []
    for name, explicit in (
        ("ledger", ctx.explicit_ledger), ("decisions", ctx.explicit_decisions)
    ):
        if explicit:
            global_options.extend([f"--{name}", str(getattr(args, name))])
    options = []
    if bool(getattr(args, "spool_only", False)):
        options.append("--spool-only")
    if ctx.explicit_inbox or args.inbox != ctx.workspace.inbox:
        options.extend(["--inbox", str(args.inbox)])
    if token is not None:
        options.append("--again")
    command = shlex.join(
        ["findings.py", *global_options, "file", *options, "--replaces", str(source), "-"]
    )
    print(f"kept {source}; file the corrected entry with: {command}", file=sys.stderr)


# ==== src/findings/inbox.py: Fold filed findings from the inbox spool into the ledger.

_GENERATED_INBOX_PART_RE = re.compile(r"^\.\d{8}-\d{6}-\d+-\d+-\d+\.part$")


def _warn_problems(issues: list[str], command: str) -> None:
    for issue in issues:
        print(f"WARN {issue}", file=sys.stderr)
    if issues:
        print(
            f"WARN {command} ran against a ledger with {len(issues)} validation "
            "problem(s). Run `check`.",
            file=sys.stderr,
        )


def _count_pending_inbox(inbox: Path) -> tuple[int, bool, list[Path]]:
    """Count filed-but-unmerged entries, and whether the spool sweep was complete.

    The completeness flag is ``_enumerate_orphan_parts``' own: a part whose
    ``stat`` raised is dropped from the list, and only the flag distinguishes
    that from a spool that held nothing. `summary` reports it; the advisory
    duplicate warning ignores it.

    Returns the count, the flag and the files that were read, so the warning
    can name the directories without walking the spool a second time.
    """
    legacy = inbox.with_suffix(".md")
    claim = inbox.with_name(f"{inbox.name}.claim")
    sources = sorted(inbox.glob("*.md"))
    orphan_parts, complete = _enumerate_orphan_parts(inbox)
    sources += orphan_parts
    # A prepared or refused batch sits in the claim, outside both the ledger and the spool.
    # Leaving it out here is the worst of the three: `related` would answer
    # "this looks new" about a finding that is already filed but unmergeable,
    # so the duplicate gets written AND the unresolved refusal stays quiet.
    if _entry_exists(claim, directory=True):
        sources += sorted(claim.glob("*.md"))
    if _entry_exists(legacy):
        sources.append(legacy)
    # A merge running in another terminal renames these files out from under the
    # glob. That is normal and means the entries are being consumed right now, so
    # a vanished file is skipped rather than crashing a read-only query.
    read: list[tuple[Path, str]] = []
    for p in sources:
        try:
            read.append((p, p.read_text(encoding="utf-8")))
        except FileNotFoundError as exc:
            if _entry_state(p) != _ENTRY_BROKEN:
                continue
            raise LedgerError(f"could not read pending filing {p}: {exc}") from exc
    # Count ENTRIES, not allocated ids. `header_ids` deliberately reports only ids
    # that are taken, and a spooled entry carries `**ID:** f-PENDING` by contract --
    # so counting ids reported 0 pending for exactly the normal case, and `related`
    # printed no warning at all about a spool that was holding work. That is the one
    # thing this function exists to prevent. Found by a push review lens, 2026-08-22.
    pending = 0
    for _, text in read:
        _lines, headers, orphans = _unfenced_header_matches(text)
        pending += len(headers) + len(orphans)
    return pending, complete, [p for p, _ in read]


def _warn_pending_inbox(inbox: Path) -> None:
    """A duplicate check that cannot see the inbox invites the duplicate.

    Entries filed during a drain are not in the ledger yet, so `related` would
    answer "looks new" about something already filed — and the collision only
    surfaces later, as a duplicate id that refuses the whole merge.
    """
    # The completeness flag belongs to `summary`, which reports it; here a
    # dropped part only weakens a duplicate warning that is advisory anyway.
    pending, _complete, sources = _count_pending_inbox(inbox)
    intake = intake_directory(inbox)
    try:
        intake_count = sum(
            1 for path in intake.iterdir()
            if not path.is_symlink() and path.is_file()
        )
    except FileNotFoundError as exc:
        if _entry_state(intake) == _ENTRY_BROKEN:
            print(f"WARN intake {intake.name}: {exc}", file=sys.stderr)
        intake_count = 0
    except OSError as exc:
        print(f"WARN intake {intake.name}: {exc}", file=sys.stderr)
        intake_count = 0
    if intake_count:
        print(
            f"NOTE {intake_count} intake entry(s) are pending in {intake}. "
            "Read them before filing.", file=sys.stderr,
        )
    if not pending:
        return
    claim = inbox.with_name(f"{inbox.name}.claim")
    # Name the directories that actually hold something; `inbox` alone may not
    # even exist when the pending entries are in the claim or at the legacy path.
    where = ", ".join(dict.fromkeys(str(p.parent) for p in sources))
    print(
        f"NOTE {pending} finding(s) are pending in {where} and are not listed "
        "below. Read them before filing.",
        file=sys.stderr,
    )
    if any(p.parent == claim for p in sources):
        try:
            intent = _read_inbox_claim_intent(claim)
        except LedgerError as exc:
            print(f"NOTE claim intent could not be read: {exc}", file=sys.stderr)
            return
        if intent is not None and intent.phase == "prepared":
            print(
                f"NOTE a prepared claim at {claim} awaits proof that its ledger "
                "write is durable; findings.py finalize-claims releases it once "
                "it is committed, and the next merge-inbox replays whatever the commit "
                "discarded",
                file=sys.stderr,
            )
        else:
            print(
                f"NOTE a previously refused batch is unresolved in {claim}; "
                "merging is blocked until it is fixed.",
                file=sys.stderr,
            )


@dataclass(frozen=True)
class _InboxMerge:
    """The files one merge works on, and whether a ledger commit finalises its claim."""

    inbox: Path
    ledger: Path
    decisions: Path
    deferred: bool
    allocation_root: Path | None

    @property
    def claim(self) -> Path:
        return self.inbox.with_name(f"{self.inbox.name}.claim")

    @property
    def legacy(self) -> Path:
        """The single-file inbox that preceded the spool directory."""
        return self.inbox.with_suffix(".md")


@dataclass(frozen=True)
class ClaimedFiling:
    """One claimed file and what this merge made of it."""

    path: Path
    # The file as claimed. Receipts are keyed on the entry texts in it.
    raw: str
    # The entries as the ledger takes them, with their ids once those are allocated.
    text: str
    # Left unwritten by an earlier prepared claim, not claimed by this merge.
    adopted: bool
    # The ids the entries carried before this merge allocated any.
    retained_ids: frozenset[str]
    assigned: tuple[str, ...] = ()
    # The receipt record of each entry, by its key in the claim intent.
    receipts: dict[str, dict[str, str]] = field(default_factory=dict)


class _MergeRefused(Exception):
    """A refusal before the ledger write. Its text is the complete diagnostic."""


def merge_inbox(
    ctx: CommandContext,
    inbox: Path,
    ledger: Path,
    *,
    decisions: Path | None = None,
    preconditions_checked: bool = False,
) -> MergeResult:
    """Run one ledger-locked merge with one nested publication fence.

    ``preconditions_checked`` tells the merge its caller already ran the deferred
    preconditions in this process, so the two full HEAD and working validations
    are not paid twice per filing.
    """
    try:
        ledger = _canonical_ledger_path(ledger)
        if decisions is None:
            decisions = ledger.parent / "decisions.md"
        decisions = _canonical_ledger_path(decisions)
        # First, before the deferred preconditions: those settle pending ledger
        # dirt by committing it, and dirt in an export is a regeneration.
        _refuse_controller_export_at(ledger, "merge-inbox")
        mode = _claim_finalisation_mode(
            ctx, ledger, merge_without_intent=ctx.intent is None
        )
        if mode == "deferred":
            if not preconditions_checked:
                _deferred_preconditions(ctx, ledger, decisions)
            intent = ctx.intent
            if intent is not None and os.environ.get(LEDGER_COMMIT_ENV) != "0":
                _settle_pending_ledger_dirt(ctx, intent)
    except LedgerReadRefused:
        raise
    except LedgerError as exc:
        print(f"FAIL {exc}", file=sys.stderr)
        return MergeResult(1)

    try:
        with _id_allocation_fence(ctx, ledger) as root:
            return _merge_inbox_clone_locked(
                ctx, _InboxMerge(inbox, ledger, decisions, mode == "deferred", root)
            )
    except LedgerReadRefused:
        raise
    except LedgerError as exc:
        print(f"FAIL {exc}", file=sys.stderr)
        return MergeResult(1)


def _merge_inbox_clone_locked(ctx: CommandContext, merge: _InboxMerge) -> MergeResult:
    """Take the per-ledger and publication locks inside the allocation fence."""
    lock = ledger_lock_path(merge.ledger)
    try:
        acquired, waited_seconds = _acquire_command_lock(ctx, lock)
    except (LedgerError, OSError) as exc:
        print(f"FAIL {exc}", file=sys.stderr)
        return MergeResult(1)
    if not acquired:
        return MergeResult(_report_ledger_lock_busy(lock, waited_seconds))

    try:
        # Read under the lock, before anything is claimed, so a refusal leaves
        # the spool untouched. The merge re-checks the text it actually appends
        # to, because the Controller regenerates without taking this lock.
        _refuse_controller_export_at(merge.ledger, "merge-inbox")
    except LedgerError as exc:
        _release_command_lock(ctx, lock)
        print(f"FAIL {exc}", file=sys.stderr)
        return MergeResult(1)
    try:
        with _publish_lock(publish_lock_path(merge.inbox)):
            _sweep_intake(ctx, merge.inbox, merge.ledger, merge.decisions)
            try:
                return _merge_inbox_publish_locked(ctx, merge)
            except _MergeRefused as exc:
                print(exc, file=sys.stderr)
                if merge.deferred:
                    _mark_refused_inbox_claim(ctx, merge.claim)
                return MergeResult(1)
            except LedgerReadRefused:
                raise
            except LedgerError as exc:
                print(f"FAIL {exc}", file=sys.stderr)
                return MergeResult(1)
    finally:
        _release_command_lock(ctx, lock)


def _refuse_entryless_filings(
    inbox: Path, legacy: Path, *, adopted: Collection[Path] = ()
) -> None:
    """Refuse the merge while a published filing carries no entry.

    Such a filing gets no receipt record, so releasing its batch would delete it
    while its receipt still reads ``published``. Checked before the claim, under
    the publish lock every writer takes, so the refusal leaves the inbox as it
    was. Refused adoptions check their claimed files before rewriting the intent.
    An empty legacy single-file inbox has no receipt and is removed.
    """
    if _entry_state(legacy) == _ENTRY_BROKEN:
        raise LedgerError(
            f"could not read legacy inbox {legacy}: it is a dangling link or cannot be looked up; "
            "repair or remove it by hand, then retry"
        )
    try:
        if _entry_exists(legacy) and not legacy.read_text(encoding="utf-8").strip():
            legacy.unlink()
    except (OSError, UnicodeError) as exc:
        raise LedgerError(f"could not read legacy inbox {legacy}: {exc}") from exc
    filings = sorted(inbox.glob("*.md"))
    if _entry_exists(legacy):
        filings.append(legacy)
    adopted_paths = set(adopted)
    filings.extend(sorted(adopted_paths))
    entryless: list[str] = []
    for path in filings:
        try:
            text = path.read_text(encoding="utf-8")
        except FileNotFoundError as exc:
            if _entry_state(path) != _ENTRY_BROKEN:
                continue
            raise LedgerError(f"could not read filing {path}: {exc}") from exc
        except UnicodeError as exc:
            if path in adopted_paths:
                # The source read retains its existing deterministic refusal.
                continue
            raise LedgerError(f"could not read filing {path}: {exc}") from exc
        except OSError as exc:
            raise LedgerError(f"could not read filing {path}: {exc}") from exc
        if not _unfenced_header_matches(text)[1]:
            entryless.append(str(path))
    if entryless:
        raise LedgerError(
            f"published filings with no findings: {', '.join(entryless)}. The "
            "inbox and receipts are unchanged; correct or remove each filing "
            "and its receipt by hand, then merge again"
        )


def _merge_inbox_publish_locked(ctx: CommandContext, merge: _InboxMerge) -> MergeResult:
    """Fold anything filed in the inbox into the ledger.

    **Each entry is published under a receipt and claimed before it is read.** A
    writer records a receipt naming its intended file, completes a ``.md.part``,
    then hard-links the part to that name with ``os.link``. The merger claims every
    ``.md`` name in the inbox without consulting its receipt, because that name
    only ever appears on a complete file, and first adopts the parts an
    interrupted writer left. The rename this once used is NOT the
    publication mechanism and has not been since the receipt protocol landed —
    the part's own name is removed only after the receipt is promoted. Reading a
    shared file and truncating afterwards — the obvious implementation, and the
    one this replaced — lets two filing sessions overwrite each other. Claiming
    an unpublished file would instead commit a valid-looking partial prefix while
    the writer's remaining lines disappear into an unlinked inode.

    **A refused batch is never destroyed.** A filing with no entry is refused
    where it stands, in the inbox before claiming or in the fixed claim directory
    during adoption. Every later refusal leaves the batch in that directory,
    whose path the error names. The directory records durable ownership of that
    batch; the ledger flock excludes concurrent ledger writers, while atomic
    ``mkdir`` prevents two consumers from claiming the same published files.

    Validation reuses the normal validator on a merged candidate rather than a
    second parser that could drift from the one deciding what gets worked on.
    """
    _sweep_scratch(merge.ledger.parent, lambda target: target == merge.ledger.name)
    _sweep_scratch(
        merge.inbox, lambda target: _GENERATED_INBOX_PART_RE.fullmatch(target) is not None
    )
    reconciliation = _settle_leftover_claim(ctx, merge)
    receipt_index = _adopt_spooled_parts(merge)
    claimed = _claim_filings(ctx, merge, reconciliation)
    if not claimed:
        return MergeResult(0)

    # The legacy single-file inbox is claimed by name like any other member, so
    # its presence is read back from the claim rather than tracked separately.
    # Reported only on success, never before a refusal could keep it claimed.
    legacy_claimed = (merge.claim / merge.legacy.name).exists()

    before, filings = _read_filings(ctx, merge, claimed, reconciliation)
    filings = _allocate_ids(ctx, merge, before, filings)
    body = _batch_body(filings)
    if not body:
        # Unreachable while _refuse_entryless_filings holds; never release here.
        raise LedgerError(
            f"{merge.claim} contains no findings; its published filings and receipts "
            "are preserved for inspection"
        )
    filings = _allocate_receipts(merge, receipt_index, filings, reconciliation)
    section = f"\n\n---\n\n## {datetime.now().astimezone():%Y-%m-%d} — filed through the inbox spool\n\n"
    intent = _prepared_intent(merge, filings, reconciliation)
    _persist_allocation(ctx, merge, filings, intent)

    filings, candidate = _quarantine_invalid_filings(ctx, merge, before, section, filings, intent)
    if not filings:
        _drop_empty_claim(ctx, merge.claim)
        print("merged 0 finding(s) from the inbox")
        return MergeResult(0)

    # Count what the PARSER found, never `body.count(ENTRY_MARKER)`. That
    # substring also matches a `### ` inside a fenced example, so a spool file
    # holding nothing but a quoted entry used to be appended to the ledger and
    # reported as a merged finding — a success message for zero work.
    merged_ids = sorted(header_ids(_batch_body(filings)))
    if not merged_ids:
        raise _MergeRefused(
            f"FAIL {merge.inbox} had content but no finding the parser could read, so "
            f"nothing could be merged. It is preserved at {merge.claim}. A '### ' or a "
            "header line inside a fence is an example, not an entry."
        )
    _write_merged_ledger(ctx, merge, before, candidate, merged_ids)

    # Name the allocated ids: a drain-owned filing session cannot learn them,
    # so the merge output is the place that mapping is recorded.
    assigned = [identifier for filing in filings for identifier in filing.assigned]
    _finalise_batch(ctx, merge, filings, assigned)
    if legacy_claimed:
        print(f"NOTE folded legacy findings inbox {merge.legacy}", file=sys.stderr)
    allocation = f": {' '.join(assigned)}" if assigned else ""
    print(f"merged {len(merged_ids)} finding(s) from the inbox{allocation}")
    return MergeResult(
        0, {merge.inbox / filing.path.name: list(filing.assigned) for filing in filings}
    )


def _settle_leftover_claim(ctx: CommandContext, merge: _InboxMerge) -> Reconciliation | None:
    """Finish, return or reconcile the claim an earlier merge left behind."""
    if merge.deferred:
        existing = _read_inbox_claim_intent(merge.claim)
        if existing is None:
            return None
        if existing.phase == "prepared":
            return _reconcile_inbox_claim(
                ctx, merge.claim, merge.inbox, merge.ledger, merge.decisions
            )
    _recover_inbox_claim(
        ctx, merge.claim, merge.inbox, merge.ledger,
        publish_locked=True, durable_replay=not merge.deferred,
    )
    return None


def _adopt_spooled_parts(merge: _InboxMerge) -> ReceiptIndex:
    """Publish what an interrupted writer completed, and return the receipts it used."""
    inbox = merge.inbox
    try:
        index = _receipt_index(inbox, _merge_receipt_digests(
            inbox, merge.legacy, merge.claim if merge.deferred else None
        ))
    except LedgerReadRefused:
        raise
    except LedgerError as exc:
        orphan_context = next(iter(inbox.glob(".*.part")), None)
        suffix = (
            f" while checking orphan {orphan_context}"
            if orphan_context is not None
            else ""
        )
        raise _MergeRefused(f"FAIL {exc}{suffix}") from exc
    if not _adopt_orphan_parts(inbox, index):
        raise _MergeRefused(
            f"FAIL could not adopt every orphan in {inbox}; the merge "
            "is incomplete and the orphan files were preserved."
        )
    return index


def _claim_filings(
    ctx: CommandContext,
    merge: _InboxMerge, reconciliation: Reconciliation | None
) -> list[Path]:
    """Claim every published filing, after the unwritten ones of a prepared claim."""
    if reconciliation is not None and reconciliation.refused:
        try:
            _refuse_entryless_filings(
                merge.inbox, merge.legacy, adopted=reconciliation.absent
            )
        except LedgerReadRefused:
            raise
        except LedgerError as exc:
            raise _MergeRefused(f"FAIL {exc}") from exc
    else:
        _refuse_entryless_filings(merge.inbox, merge.legacy)
    claimed = claim_spool(
        ctx, merge.inbox, merge.claim, legacy=merge.legacy,
        into_existing=reconciliation is not None and merge.claim.exists(),
    )
    if claimed is None:
        raise _MergeRefused(
            f"FAIL a previously refused batch is still unresolved: {merge.claim}\n"
            "Fix or remove it before merging again — proceeding would work the queue "
            "while a filed finding sits outside it.\n"
            "To retry: correct the files in place, move them back into the spool, and "
            "remove the empty claim directory. Nothing re-reads the claim on its own — "
            "its existence is the stop signal, so a fixed batch left there stays stranded."
        )
    return [*(reconciliation.absent if reconciliation is not None else ()), *claimed]


@contextmanager
def _keeping_batch(
    claim: Path, *caught: type[Exception], doing: str = ""
) -> Iterator[None]:
    """Refuse the merge when a step before the ledger write fails."""
    try:
        yield
    except LedgerReadRefused:
        raise
    except caught as exc:
        raise _MergeRefused(
            f"FAIL {doing}{exc}. The ledger is unchanged and the batch is preserved "
            f"at {claim}."
        ) from exc


def _read_filings(
    ctx: CommandContext,
    merge: _InboxMerge, claimed: list[Path], reconciliation: Reconciliation | None
) -> tuple[LedgerSnapshot, list[ClaimedFiling]]:
    """Read the ledger and each claimed file, with provisional ids pending again."""
    with _keeping_batch(
        merge.claim, OSError, UnicodeDecodeError, LedgerError,
        doing=f"could not read {merge.claim} while merging: ",
    ):
        ledger_text = _read_ledger_text(ctx, merge.ledger)
        _refuse_controller_export(merge.ledger, ledger_text, "merge-inbox")
        before = LedgerSnapshot(merge.ledger, ledger_text)
        filings: list[ClaimedFiling] = []
        for path in claimed:
            text = _merge_source(path, before)
            adopted = reconciliation is not None and path in reconciliation.absent
            if reconciliation is not None and adopted:
                text = _reset_nonfixed_ids(
                    text,
                    header_ids(text) - reconciliation.provisional_ids.get(path.name, set())
                    if reconciliation.refused else reconciliation.fixed,
                )
            filings.append(ClaimedFiling(
                path, path.read_text(encoding="utf-8"), text, adopted,
                frozenset(header_ids(text)),
            ))
        return before, filings


def _allocate_ids(
    ctx: CommandContext,
    merge: _InboxMerge,
    before: LedgerSnapshot,
    filings: list[ClaimedFiling],
) -> list[ClaimedFiling]:
    """Give every pending entry its id."""
    # Seeded from the whole batch before a single id is handed out, not just
    # from the ledger: a file that picked its own id is still a claim on that
    # number, and allocating it a second time is the very collision the
    # PENDING form exists to remove.
    retained = set().union(*(filing.retained_ids for filing in filings))
    taken = header_ids(before.text) | retained
    # The filing date is resolved only when there is actually an id to
    # mint. A file that already carries its id needs no date, and
    # refusing it over its NAME would reject a batch this command has
    # no quarrel with.
    pending = {
        filing.path for filing in filings
        if any(
            match.group("id") == PENDING_ID
            for _, _, match in _unfenced_header_matches(filing.text)[1]
        )
    }
    allocated: list[ClaimedFiling] = []
    with _keeping_batch(merge.claim, LedgerError):
        if retained:
            _set_claim_id_reservation(
                ctx.id_reservations, merge.claim, retained, retain_previous=True
            )
        if retained or pending:
            taken.update(_clone_allocation_ids(
                merge.allocation_root, merge.ledger, retained=retained,
                own_claim=merge.claim,
            ))
        for filing in filings:
            if filing.path in pending:
                text, minted = assign_pending_ids(
                    filing.text, _spool_file_date(filing.path, merge.legacy), taken
                )
                filing = replace(filing, text=text, assigned=tuple(minted))
            allocated.append(filing)
    return allocated


def _reusable_receipt_name(
    merge: _InboxMerge, reconciliation: Reconciliation | None,
    filing_key: str, published: str,
) -> str | None:
    """The receipt an earlier claim recorded for this entry, unless it no longer fits."""
    if reconciliation is None:
        return None
    name = reconciliation.receipt_names.get(filing_key)
    if name is None or not reconciliation.refused:
        return name
    # A refused batch may have been corrected by hand since. Only the key of a
    # single-entry filing is its published name.
    receipt = _read_receipt(receipt_directory(merge.inbox) / name)
    fits = (
        filing_key == published
        and receipt is not None
        and receipt["published"] == published
    )
    return name if fits else None


def _allocate_receipts(
    merge: _InboxMerge,
    index: ReceiptIndex,
    filings: list[ClaimedFiling],
    reconciliation: Reconciliation | None,
) -> list[ClaimedFiling]:
    """Give every entry of the batch its own receipt."""
    allocated_names: set[str] = set()
    result: list[ClaimedFiling] = []
    for filing in filings:
        published = filing.path.name
        headers = _unfenced_header_matches(filing.text)[1]
        entry_texts = _receipt_entry_texts(filing.raw)
        receipts: dict[str, dict[str, str]] = {}
        for entry_index, entry_text in enumerate(entry_texts):
            identifier = headers[entry_index][2].group("id")
            filing_key = (
                published if len(entry_texts) == 1 else f"{published}#{entry_index}"
            )
            name = _reusable_receipt_name(merge, reconciliation, filing_key, published)
            if name is None:
                name = _allocate_receipt_path(
                    merge.inbox, index, entry_text, published, identifier, allocated_names
                ).name
            if name in allocated_names:
                raise LedgerError(
                    f"duplicate receipt name {name} was allocated "
                    "to more than one claimed entry"
                )
            allocated_names.add(name)
            receipts[filing_key] = {
                "id": identifier, "published": published, "receipt": name,
            }
        result.append(replace(filing, receipts=receipts))
    return result


def _prepared_intent(
    merge: _InboxMerge,
    filings: list[ClaimedFiling],
    reconciliation: Reconciliation | None,
) -> InboxClaimIntent:
    """The durable record from which a crashed or refused merge is replayed."""
    intent = InboxClaimIntent(
        phase="prepared",
        claimed=tuple(filing.path for filing in filings),
        ids=sorted(header_ids(_batch_body(filings))),
        receipt_ids={
            key: receipt for filing in filings for key, receipt in filing.receipts.items()
        },
    )
    if not merge.deferred:
        return intent
    if reconciliation is not None and reconciliation.refused:
        fixed = set().union(*(filing.retained_ids for filing in filings))
    else:
        fixed = set(reconciliation.fixed if reconciliation is not None else ()).union(
            *(header_ids(filing.raw) for filing in filings if not filing.adopted)
        )
    earlier = reconciliation.provisional_ids if reconciliation is not None else {}
    return replace(intent, fixed=fixed, provisional_ids={
        filing.path.name: (
            set(filing.assigned)
            | earlier.get(filing.path.name, set())
            | (header_ids(filing.raw) - fixed if filing.adopted else set())
        )
        for filing in filings
    })


def _persist_allocation(
    ctx: CommandContext,
    merge: _InboxMerge, filings: list[ClaimedFiling], intent: InboxClaimIntent
) -> None:
    """Record the allocation, then rewrite the claimed files with it.

    An id is handed out in this merge and nowhere else. The right rule depends on
    the outcome:
      * a refusal after this leaves the batch in the claim to be corrected and
        adopted. Deferred refusals keep per-filing provisional provenance
        across an interrupted rewrite. Adoption resets those provisional ids
        per filing and allocates them again;
      * once the ledger write may have happened, the ids must survive. The
        ledger write and spool release are two filesystem steps. A crash
        between them leaves the findings merged but still claimed. Replaying
        `f-PENDING` would append them a second time, so recovery re-proposes the
        on-disk ids and hits the duplicate check — a loud stop instead of a
        double entry.
    """
    with _keeping_batch(merge.claim, LedgerError, OSError):
        _save_claim_intent(ctx, merge.claim, intent)
        if any(filing.assigned for filing in filings):
            for filing in filings:
                _atomic_write(filing.path, filing.text + "\n", durable_directory=True)


def _batch_body(filings: Collection[ClaimedFiling]) -> str:
    return "\n\n".join(filing.text for filing in filings).strip()


def _folded_ledger(
    before: LedgerSnapshot, section: str, filings: Collection[ClaimedFiling]
) -> LedgerSnapshot:
    """The ledger with these filings appended under the dated section."""
    if not filings:
        return before
    return LedgerSnapshot(
        before.path, before.text.rstrip() + section + _batch_body(filings) + "\n"
    )


def _candidate_issues(
    ctx: CommandContext,
    merge: _InboxMerge,
    before: LedgerSnapshot,
    candidate: LedgerSnapshot,
    filings: Collection[ClaimedFiling],
) -> list[str]:
    """What is wrong with a ledger that newly holds ``filings``."""
    found = _validate_snapshot(candidate)
    if _impact_queue_enabled():
        for filing in filings:
            findings, _problems, _vocabulary = parse(
                merge.ledger, text=_entry_candidate_text(filing.text, before)
            )
            for finding in findings:
                found += _impact_admission_issues(finding, filing.path)
                found += _repeated_field_issues(finding, filing.path)
    if not found and merge.deferred:
        valid_pair, pair_detail = _validate_candidate_pair(ctx, candidate, merge.decisions)
        if not valid_pair:
            found.append(f"merged candidate does not validate: {pair_detail}")
    return found


def _quarantine_invalid_filings(
    ctx: CommandContext,
    merge: _InboxMerge,
    before: LedgerSnapshot,
    section: str,
    filings: list[ClaimedFiling],
    intent: InboxClaimIntent,
) -> tuple[list[ClaimedFiling], LedgerSnapshot]:
    """Set aside the filings that alone break the ledger, and return the rest merged.

    The merge is refused instead when the ledger was already invalid, or when no
    single filing explains the problem.
    """
    candidate = _folded_ledger(before, section, filings)
    issues = _candidate_issues(ctx, merge, before, candidate, filings)
    if not issues:
        return filings, candidate

    quarantined: dict[str, str] = {}
    if not _candidate_issues(ctx, merge, before, before, ()):
        for filing in filings:
            alone = _folded_ledger(before, section, [filing])
            own_issues = _candidate_issues(ctx, merge, before, alone, [filing])
            if own_issues:
                quarantined[filing.path.name] = (
                    own_issues[0].replace("\r", " ").replace("\n", " ")
                )
    kept = [filing for filing in filings if filing.path.name not in quarantined]
    candidate = _folded_ledger(before, section, kept)
    if not quarantined or _candidate_issues(ctx, merge, before, candidate, kept):
        raise _MergeRefused("\n".join([
            *(f"FAIL {issue}" for issue in issues),
            "",
            "refusing to merge: the result would not validate. The ledger is "
            f"unchanged and the batch is preserved at {merge.claim}. Fix it there.",
        ]))
    _write_quarantined_inbox_receipts(merge.inbox, intent.receipts, quarantined)
    _recover_inbox_quarantines(ctx, merge.claim, merge.inbox, intent)
    return kept, candidate


def _write_merged_ledger(
    ctx: CommandContext,
    merge: _InboxMerge,
    before: LedgerSnapshot,
    candidate: LedgerSnapshot,
    merged_ids: list[str],
) -> None:
    """Register what the commit must prove, then replace the ledger."""
    command = ctx.intent.command if ctx.intent is not None else "merge-inbox"
    _register_ledger_commit(
        ctx,
        f"docs(findings): {command} {' '.join(merged_ids)}",
        merged_ids,
        _finding_entries_postcondition([
            _finding_expectation(finding)
            for finding in candidate.parsed[0]
            if finding.id in merged_ids
        ]),
    )
    try:
        _write_if_unchanged(
            ctx, merge.ledger, before.text, candidate.text, durable_directory=True
        )
    except LedgerReadRefused:
        raise
    except (LedgerError, OSError) as exc:
        # Not a _MergeRefused: the write may have landed, so the claim must not
        # be recorded as never written.
        raise LedgerError(
            f"{exc}. The ledger may already have changed and the batch is "
            f"preserved at {merge.claim}."
        ) from exc


def _finalise_batch(
    ctx: CommandContext,
    merge: _InboxMerge, filings: list[ClaimedFiling], assigned: list[str]
) -> None:
    """Release the claim, or leave that to the ledger commit that proves the write."""
    if merge.deferred:
        active = ctx.intent
        if active is not None:
            active.claim = merge.claim
            active.finalize = lambda: _finalize_claim(
                ctx, merge.claim, merge.inbox, merge.ledger, merge.decisions, "deferred",
                _finalize_inbox_claim_locked,
            )
            active.provisional = tuple(assigned)
        return
    # Receipt finalisation and claim release are one publish transaction. A
    # concurrent `cmd_file` takes this same lock; without it, it can publish
    # after the receipt is written and then rewrite `merged` back to
    # `published` while the claim is still being released.
    _write_merged_receipts(merge.inbox, [
        (receipt["receipt"], receipt["published"], receipt["id"])
        for filing in filings for receipt in filing.receipts.values()
    ])
    release_spool(
        ctx, merge.claim, merge.inbox, [filing.path for filing in filings], publish_locked=True
    )


def inbox_filed_by(inbox: Path, sessions: set[str]) -> list[str]:
    """List attributed entries and parts completely, without locks or writes."""
    try:
        paths = sorted(inbox.iterdir())
    except FileNotFoundError as exc:
        if _entry_state(inbox) != _ENTRY_BROKEN:
            return []
        raise LedgerError(f"could not enumerate findings inbox {inbox}: {exc}") from exc
    except OSError as exc:
        raise LedgerError(f"could not enumerate findings inbox {inbox}: {exc}") from exc
    names = []
    for path in paths:
        if path.suffix not in {".md", ".part"}:
            continue
        try:
            fd = os.open(path, os.O_RDONLY | os.O_NONBLOCK | os.O_NOFOLLOW)
            with os.fdopen(fd, "rb") as stream:
                if not stat.S_ISREG(os.fstat(stream.fileno()).st_mode):
                    raise LedgerError(f"findings inbox {path}: not a regular file")
                contents = stream.read().decode("utf-8")
            for match in FILED_FROM_RE.finditer(_unfenced_text(contents)):
                stamp = match.group().split("**Filed from:**", 1)[1].strip().split()[0]
                if stamp in sessions:
                    names.append(path.name)
                    break
        except (OSError, UnicodeError) as exc:
            raise LedgerError(f"could not read findings inbox {path}: {exc}") from exc
    return names


def cmd_inbox_filed_by(ctx: CommandContext, args: argparse.Namespace) -> int:
    names = inbox_filed_by(args.inbox, set(args.session))
    print(json.dumps(names, ensure_ascii=True))
    return 0


def cmd_merge_inbox(ctx: CommandContext, args: argparse.Namespace) -> int:
    """CLI entry point over the shared inbox merge implementation."""
    return merge_inbox(
        ctx, args.inbox, args.ledger, decisions=_args_decisions(args),
    ).returncode


# ==== src/findings/pick.py: Pick claims: which live session holds which finding.

PICK_CLAIM_LOCK_WAIT_SECONDS = 5.0
PICK_CLAIM_VERSION = 1
PICK_CLAIM_ANCESTOR_MAX = 16
# Parsed /proc stat fields start at field 3 after "pid (comm) "; ppid is 4, starttime is 22.
PICK_STAT_FIRST_FIELD = 3
PICK_STAT_PPID_INDEX = 4 - PICK_STAT_FIRST_FIELD
PICK_STAT_STARTTIME_INDEX = 22 - PICK_STAT_FIRST_FIELD
PICK_STAT_MIN_FIELDS = PICK_STAT_STARTTIME_INDEX + 1


def _pick_process_stat(pid: int) -> tuple[str | None, OSError | None]:
    """Local copy of the supervisor's /proc read; keep this script vendorable."""
    try:
        return Path(f"/proc/{pid}/stat").read_text(encoding="utf-8"), None
    except OSError as exc:
        return None, exc
    except UnicodeError:
        return None, None


def _pick_stat_fields(raw: str | None) -> list[str] | None:
    if raw is None:
        return None
    marker = raw.rfind(") ")
    if marker < 0:
        return None
    fields = raw[marker + 2:].split()
    if (
        len(fields) < PICK_STAT_MIN_FIELDS
        or not fields[PICK_STAT_STARTTIME_INDEX].isascii()
        or not fields[PICK_STAT_STARTTIME_INDEX].isdigit()
    ):
        return None
    return fields


def _pick_owner_identity() -> tuple[int, int] | None:
    override = os.environ.get("FINDINGS_CLAIM_OWNER_PID")
    if override is not None:
        if not re.fullmatch(r"[1-9][0-9]*", override):
            return None
        pid = int(override)
        fields = _pick_stat_fields(_pick_process_stat(pid)[0])
        return (pid, int(fields[PICK_STAT_STARTTIME_INDEX])) if fields is not None else None
    pid = os.getppid()
    for _hop in range(PICK_CLAIM_ANCESTOR_MAX):
        if pid <= 1:
            break
        raw, _error = _pick_process_stat(pid)
        fields = _pick_stat_fields(raw)
        if fields is None or raw is None:
            break
        comm = raw[raw.find("(") + 1:raw.rfind(") ")]
        if comm in {"claude", "grok"}:
            return pid, int(fields[PICK_STAT_STARTTIME_INDEX])
        if not fields[PICK_STAT_PPID_INDEX].isdigit():
            break
        parent = int(fields[PICK_STAT_PPID_INDEX])
        if parent == pid:
            break
        pid = parent
    return None


def _pick_owner_state(pid: int, start: int) -> str:
    """Mirror d-20260919-20: only proven absence or PID reuse ends a claim."""
    raw, error = _pick_process_stat(pid)
    fields = _pick_stat_fields(raw)
    if fields is not None:
        return "live" if int(fields[PICK_STAT_STARTTIME_INDEX]) == start else "gone"
    if error is not None and error.errno in {errno.ENOENT, errno.ESRCH}:
        try:
            os.kill(pid, 0)
        except ProcessLookupError:
            return "gone"
        except (OSError, OverflowError, ValueError):
            pass
    return "unprovable"


def _pick_claim_directory(root: Path) -> Path:
    return _git_common_directory(root, "pick claim storage unavailable") / "findings-picks"


@contextmanager
def _pick_claim_lock(directory: Path) -> Iterator[None]:
    directory.mkdir(exist_ok=True)
    try:
        with _publish_lock(directory / "lock", PICK_CLAIM_LOCK_WAIT_SECONDS):
            yield
    except PublishLockBusyError as exc:
        raise LedgerError(f"pick claim lock busy: {directory / 'lock'}") from exc


def _pick_claim_records(
    directory: Path, *, prune: bool = False,
) -> tuple[dict[str, dict[str, object] | None], list[str]]:
    records: dict[str, dict[str, object] | None] = {}
    diagnostics: list[str] = []
    try:
        paths = sorted(directory.iterdir())
    except FileNotFoundError as exc:
        if _entry_state(directory) != _ENTRY_BROKEN:
            return records, diagnostics
        raise LedgerError(
            f"pick claim directory {directory} is a dangling link or cannot be looked up; "
            "repair or remove it by hand, then retry"
        ) from exc
    for path in paths:
        fid = path.stem
        if path.suffix != ".json" or ID_RE.fullmatch(fid) is None:
            continue
        try:
            record = json.loads(path.read_text(encoding="utf-8"))
            if (
                not isinstance(record, dict) or record.get("version") != PICK_CLAIM_VERSION
                or record.get("id") != fid
                or type(record.get("owner_pid")) is not int
                or record["owner_pid"] <= 0
                or type(record.get("owner_start")) is not int
                or record["owner_start"] < 0
                or not isinstance(record.get("session"), str)
                or not isinstance(record.get("claimed_at"), str)
            ):
                raise ValueError("invalid pick claim fields")
        except _READ_JSON_ERRORS as exc:
            records[fid] = None
            diagnostics.append(f"WARN unreadable pick claim {path}: {exc}")
            continue
        if _pick_owner_state(record["owner_pid"], record["owner_start"]) == "gone":
            if prune:
                path.unlink()
            continue
        records[fid] = record
    return records, diagnostics


def _pick_claim_is_own(record: dict[str, object] | None, owner: tuple[int, int] | None) -> bool:
    return record is not None and owner is not None and (
        record["owner_pid"], record["owner_start"]
    ) == owner


def _pick_claim_reason(directory: Path, fid: str, record: dict[str, object] | None) -> str:
    path = directory / f"{fid}.json"
    if record is None:
        return f"claimed by session unknown pid unknown since unknown: {path}"
    return (
        f"claimed by session {record['session']} pid {record['owner_pid']} "
        f"since {record['claimed_at']}: {path}"
    )


def _closing_operations(finding: Finding) -> list[str]:
    """Identify the entry's closures by the one receipt field no later write refreshes."""
    operations: list[str] = []
    for line in _unfenced_body(finding).splitlines():
        if not line.startswith(LEDGER_META_PREFIX):
            continue
        try:
            data = json.loads(line[len(LEDGER_META_PREFIX):-len(LEDGER_META_SUFFIX)])
            closing = data["command"] == "close" or (
                data["command"] == "set-header"
                and data["options"]["headers"].get("Status") in STATUSES - {"open"}
            )
            if closing:
                operations.append(data["operation"])
        except (ValueError, KeyError, TypeError, AttributeError):
            continue  # Damaged metadata identifies no closure.
    return operations


def _unpublished_closures(
    root: Path, ledger: Path, findings: list[Finding]
) -> dict[str, str]:
    """Map findings open here to the unmerged local branch or upstream that closed them.

    A pick claim ends at the closing session's cluster boundary, possibly hours before
    its commit is pushed; the commit itself is already in the clone's shared refs. A
    closure whose receipt this ledger also holds was reopened here and hides nothing.
    """
    open_here = {finding.id: finding for finding in findings if finding.status == "open"}
    if not open_here or not _unpublished_closure_enabled():
        return {}
    relative = next(path for path, kind in MERGE_DRIVER_LEDGERS.items() if kind == "findings")
    if _canonical_ledger_path(root / relative) != _canonical_ledger_path(ledger):
        return {}
    if _git_for_ledger(root, "rev-parse", "--quiet", "--verify", "HEAD^{commit}").returncode != 0:
        return {}  # No commit yet, so nothing can be unmerged.
    # Fails without output for a detached HEAD and for an absent or deleted upstream.
    upstream = _git_for_ledger(
        root, "rev-parse", "--quiet", "--verify", "--symbolic-full-name", "@{upstream}"
    ).stdout.split()
    listing = _allocation_git(
        root, "for-each-ref", "--no-merged", "HEAD", "--format=%(objectname) %(refname)",
        "refs/heads", *upstream,
    ).stdout
    closures: dict[str, str] = {}
    seen: set[str] = set()
    for record in listing.splitlines():
        commit, ref = record.split(" ", 1)
        blob = _head_file_blob(root, commit, relative, strict=True)
        if blob is None or blob in seen:
            continue
        seen.add(blob)
        text = _allocation_git(root, "cat-file", "blob", blob).stdout
        # Ledgers reach many megabytes, so parse only one whose header lines show a closure.
        headers = (HEADER_RE.match(line) for line in text.splitlines() if line.startswith("* **ID:** "))
        if not any(
            match and match["id"] in open_here and match["status"] != "open" for match in headers
        ):
            continue
        for closed in parse(ledger, text=text)[0]:
            if closed.status == "open" or closed.id not in open_here or closed.id in closures:
                continue
            operations = _closing_operations(closed)
            if operations and operations[-1] in _closing_operations(open_here[closed.id]):
                continue
            closures[closed.id] = ref
    return closures


def _write_pick_claims(
    directory: Path, ids: list[str], owner: tuple[int, int],
    records: dict[str, dict[str, object] | None], label: str,
) -> None:
    created: list[Path] = []
    try:
        for fid in ids:
            if _pick_claim_is_own(records.get(fid), owner):
                continue
            path = directory / f"{fid}.json"
            # Include the attempted path: a directory fsync can fail after rename.
            created.append(path)
            _atomic_write(path, json.dumps({
                "version": PICK_CLAIM_VERSION, "id": fid, "owner_pid": owner[0],
                "owner_start": owner[1], "session": label,
                "claimed_at": datetime.now(timezone.utc).isoformat(),
            }) + "\n", durable_directory=True)
    except OSError as exc:
        failed_path = path
        for path in created:
            try:
                path.unlink(missing_ok=True)
            except OSError as cleanup:
                print(
                    f"pick claim rollback failed: {path}: {cleanup}; "
                    f"run unclaim {path.stem}", file=sys.stderr,
                )
        raise LedgerError(f"pick claim write failed: {failed_path}: {exc}") from exc


# ==== src/findings/queue.py: The commands that read the queue: next, list, summary, related and decisions.

CO_LOCATED_MAX = 2

NEXT_OUTCOME_CLUSTER = "cluster"
NEXT_OUTCOME_EMPTY = "empty"
NEXT_OUTCOME_BLOCKED_ONLY = "blocked-only"


def _summary_waiting_row(finding: Finding) -> str:
    """One waiting row: id, the slug it waits on, and its heading."""
    return f"  {finding.id}  {finding.blocked}  {finding.title}"


def _answered_summary(
    buckets: SummaryBuckets, spool: Path
) -> tuple[SummaryBuckets, list[dict[str, str]]]:
    """Read one answers spool and its claim without locking or applying answers."""
    if not _answered_spool_enabled():
        return buckets, []
    claim = spool.with_name(spool.name + ".claim")
    directories = [spool]
    try:
        if stat.S_ISDIR(claim.stat().st_mode):
            intent_path = _claim_intent_path(claim)
            try:
                manual_repair = _claim_flag(_load_claim_record(claim), "manual_repair")
            except FileNotFoundError:
                directories.append(claim)
            except _READ_JSON_ERRORS as exc:
                print(f"WARNING {intent_path}: {exc}", file=sys.stderr)
            else:
                if not manual_repair:
                    directories.append(claim)
    except FileNotFoundError:
        pass
    except OSError as exc:
        print(f"WARNING {claim}: {exc}", file=sys.stderr)
        return buckets, []
    paths = []
    for directory in directories:
        try:
            with os.scandir(directory) as entries:
                paths.extend(Path(entry.path) for entry in entries if entry.name.endswith(".md"))
        except FileNotFoundError:
            continue
        except OSError as exc:
            print(f"WARNING {directory}: {exc}", file=sys.stderr)
            return buckets, []
    answerable = {finding.id: finding for finding in buckets.product}
    answered: dict[str, dict[str, str]] = {}
    for path in sorted(paths, key=lambda path: path.as_posix()):
        try:
            text = path.read_text(encoding="utf-8")
        except FileNotFoundError:
            continue
        except _READ_ERRORS as exc:
            print(f"WARNING {path}: {exc}", file=sys.stderr)
            continue
        lines = text.splitlines()
        answer = _parse_answer_contents(text, lines, _fence_mask(lines))
        if answer is None:
            print(f"WARNING {path}: invalid answer contents", file=sys.stderr)
            continue
        fid, _decision = answer
        if fid not in answerable or fid in answered:
            continue
        stamp = re.match(r"^(\d{8}-\d{6})-", path.name)
        answered_at = stamp.group(1) if stamp else path.name[:-3]
        if not answered_at:
            print(f"WARNING {path}: answer filename has no timestamp or name", file=sys.stderr)
            continue
        answered[fid] = {
            "id": fid,
            "heading": answerable[fid].title,
            "answered_at": answered_at,
        }
    return replace(buckets, product=tuple(
        finding for finding in buckets.product if finding.id not in answered
    )), list(answered.values())


def _render_answered_text(answered: list[dict[str, str]]) -> None:
    print("Answered — applied at the next drain step")
    for row in answered:
        print(f"  {row['id']}  {row['answered_at']}  {row['heading']}")


def _render_summary_text(
    buckets: SummaryBuckets, counts_line: str, pending: int, inbox_complete: bool,
    answered: list[dict[str, str]] | None = None,
) -> None:
    """The overview: counts line, then who waits, then what is drainable."""
    print(counts_line)
    print()
    print("WAITING ON YOU")
    # Product answers and preconditions are the two human-facing groups.
    # Omit empty groups.
    for label, rows in (
        ("product decisions", buckets.product),
        ("preconditions", buckets.preconditions),
    ):
        if not rows:
            continue
        print(f"{label} ({len(rows)})")
        for finding in rows:
            print(_summary_waiting_row(finding))
    if answered:
        print()
        print("ANSWERED")
        _render_answered_text(answered)
    print()
    print("PICKABLE")
    print(f"  {len(buckets.pickable)} pickable finding(s)")
    for finding in buckets.pickable:
        print(f"  {finding.id}  {finding.area}  {finding.entry}  {finding.title}")
    print()
    print("BLOCKED")
    # Grouped by slug so two findings waiting on the same thing read as one
    # clearance. Each row repeats its slug: a row lifted out of this section
    # must still say what it waits on.
    by_slug: dict[str, list[Finding]] = {}
    for finding in buckets.external:
        by_slug.setdefault(finding.blocked, []).append(finding)
    for slug, rows in by_slug.items():
        print(f"{slug} ({len(rows)})")
        for finding in rows:
            print(f"  {finding.id}  {slug}  {finding.title}")
    print()
    print("PENDING INBOX")
    if inbox_complete:
        print(f"pending inbox: {pending}")
    else:
        print(f"pending inbox: {pending} (incomplete scan)")


def _summary_json_payload(
    buckets: SummaryBuckets,
    counts_line: str,
    pending: int,
    inbox_complete: bool,
    validation_problems: int,
) -> dict[str, object]:
    """The versioned object the drain's preflight and `kit findings` read."""

    def waiting_rows(rows: tuple[Finding, ...], row_class: str) -> list[dict[str, str]]:
        return [
            {
                "id": finding.id,
                "blocked": finding.blocked,
                "heading": finding.title,
                "class": row_class,
            }
            for finding in rows
        ]

    return {
        "schema": FINDINGS_SUMMARY_SCHEMA,
        "counts": {
            "total": buckets.total,
            "handled": buckets.handled,
            "rejected": buckets.rejected,
            "open": buckets.open_,
            "pickable": len(buckets.pickable),
            "decisions": len(buckets.product),
            "preconditions": len(buckets.preconditions),
            "external": len(buckets.external),
            "blocked": buckets.blocked,
            "pending_inbox": pending,
            "skipped_tooling": len(buckets.skipped_tooling),
        },
        "summary_line": counts_line,
        "waiting": (
            waiting_rows(buckets.product, "answerable")
            + waiting_rows(buckets.preconditions, "precondition")
        ),
        "pickable": [
            {
                "id": finding.id,
                "area": finding.area,
                "entry": finding.entry,
                "heading": finding.title,
            }
            for finding in buckets.pickable
        ],
        "external": [
            {"id": finding.id, "blocked": finding.blocked, "heading": finding.title}
            for finding in buckets.external
        ],
        "pending_inbox_complete": inbox_complete,
        "validation_problems": validation_problems,
    }


def cmd_summary(ctx: CommandContext, args: argparse.Namespace) -> int:
    """One read-only overview of the ledger: text, or ``--json`` for consumers.

    Read-only and lock-free, like ``list``. A ledger with validation problems
    still answers with counts and warns on stderr, so one damaged entry does not
    hide the rest of the queue; only an unparseable ledger fails.
    """
    ledger = _read_snapshot(ctx, args.ledger)
    findings, problems, vocabulary = ledger.parsed
    issues = validate(findings, problems, vocabulary)
    _warn_problems(issues, "summary")
    buckets = summary_buckets(
        findings, exclude_tooling=getattr(args, "exclude_tooling", False),
        tooling_areas=load_tooling_areas(ledger.lines, ledger.fence_states),
    )
    # The inbox names the checkout whose spools apply: `kit findings` pairs a
    # scratch copy of the upstream ledger with the checkout's own inbox.
    buckets, answered = _answered_summary(
        buckets, args.inbox.with_name(ctx.workspace.answers.name)
    )
    pending, inbox_complete, _sources = _count_pending_inbox(args.inbox)
    counts_line = _summary_counts_line(buckets)
    if getattr(args, "exclude_tooling", False):
        counts_line += f" · skipped tooling: {len(buckets.skipped_tooling)}"
    if _json_requested(args):
        payload = _summary_json_payload(
            buckets, counts_line, pending, inbox_complete, len(issues)
        )
        if _answered_spool_enabled():
            payload["answered"] = answered
        return _print_json(payload)
    _render_summary_text(buckets, counts_line, pending, inbox_complete, answered)
    if getattr(args, "exclude_tooling", False):
        print(f"skipped tooling: {len(buckets.skipped_tooling)} pickable finding(s)")
    return 0


def _raw_entry_records(
    ledger: LedgerSnapshot, raw: bytes
) -> dict[int, dict[str, str]]:
    """Hash each entry's exact source-byte slice and retain its section.

    A Controller finding has no byte slice of its own (the export is one JSON
    payload), so its record carries the digest of its canonical JSON object,
    computed at parse time.

    The parser intentionally works on decoded lines, but the planner digest is
    a source identity. Re-encode the decoded ``splitlines(keepends=True)``
    chunks only to recover their byte offsets; UTF-8 is round-tripping here, and
    the hash itself is taken from the original bytes, including CRLF and spaces.
    """
    path, lines, fence_states = ledger.path, ledger.lines, ledger.fence_states
    chunks = ledger.text.splitlines(keepends=True)
    if len(lines) != len(chunks):
        raise LedgerError(f"could not map source lines in {path} to byte offsets")
    offsets: list[int] = [0]
    for chunk in chunks:
        offsets.append(offsets[-1] + len(chunk.encode("utf-8")))
    records: dict[int, dict[str, str]] = {}
    for finding in ledger.parsed[0]:
        if finding.source_sha256 is not None:
            records[finding.line] = {
                "entry_sha256": finding.source_sha256,
                "section": finding.section,
            }
            continue
        start_index = finding.line - 1
        if start_index < 0 or start_index >= len(lines):
            raise LedgerError(
                f"could not locate entry {finding.id} in source bytes of {path}"
            )
        end_index = len(lines)
        for index in range(start_index + 1, len(lines)):
            if fence_states[index] is not FenceState.OUTSIDE:
                continue
            if lines[index].startswith(("### ", "## ")):
                end_index = index
                break
        entry_bytes = raw[offsets[start_index] : offsets[end_index]]
        records[finding.line] = {
            "entry_sha256": _sha256_bytes(entry_bytes),
            "section": finding.section,
        }
    return records


def _list_json_records(
    rows: list[Finding],
    tooling_areas: frozenset[str],
    *,
    include_body: bool = False,
    raw_records: dict[int, dict[str, str]] | None = None,
) -> list[dict[str, object]]:
    """One JSON object per finding; field values are the Finding attributes."""
    result: list[dict[str, object]] = []
    for f in rows:
        record: dict[str, object] = {
            "id": f.id,
            "status": f.status,
            "area": f.area,
            "root": f.root,
            "entry": f.entry,
            "blocked": f.blocked,
            "heading": f.title,
            "tooling": f.area in tooling_areas,
        }
        if include_body:
            record.update(
                {
                    "body": _unfenced_body(f),
                }
            )
        if raw_records is not None:
            record.update(raw_records[f.line])
        result.append(record)
    return result


def cmd_list(ctx: CommandContext, args: argparse.Namespace) -> int:
    ledger_bytes: bytes | None = None
    if _json_requested(args):
        ledger_bytes = _read_ledger_bytes(ctx, args.ledger)
        ledger = LedgerSnapshot(args.ledger, ledger_bytes.decode("utf-8"))
    else:
        ledger = _read_snapshot(ctx, args.ledger)
    findings, problems, vocabulary = ledger.parsed
    # Full validation, not just parse problems: an entry with an invented area
    # parses fine, so a structural-only warning would let `related` answer
    # "looks new" about a finding that is already recorded.
    issues = validate(findings, problems, vocabulary)
    _warn_problems(issues, "list")
    if getattr(args, "strict", False) and issues:
        return 1
    rows = findings
    if args.open:
        rows = [f for f in rows if f.status == "open"]
    if args.area:
        rows = [f for f in rows if f.area == args.area]
    if args.root:
        rows = [f for f in rows if f.root == args.root]
    if _json_requested(args):
        raw_records = (
            _raw_entry_records(ledger, cast(bytes, ledger_bytes))
            if getattr(args, "raw", False)
            else None
        )
        return _print_json(
            _list_json_records(
                rows,
                load_tooling_areas(ledger.lines, ledger.fence_states),
                include_body=getattr(args, "body", False),
                raw_records=raw_records,
            )
        )
    if not rows:
        print("(none)")
        return 0
    for f in rows:
        print(f.summary())
    return 0


@dataclass(frozen=True)
class RelatedDecisions:
    """Settled decisions that concern a cluster, with the files each touching one shares."""

    binding: list[Decision]
    touching: list[tuple[Decision, set[str]]]


def _related_decisions(
    ctx: CommandContext,
    members: list[Finding], decisions_path: Path, ledger: LedgerSnapshot
) -> RelatedDecisions:
    """Find the settled decisions the session must see BEFORE it forms its own view.

    This is the anti-oscillation mechanism: findings are worked in fresh contexts, so
    without it a later run re-derives a question an earlier one settled and can land on
    the other option.

    Two groups, and the difference between them is load-bearing. A decision that NAMES
    the cluster (or is named by it) binds. A decision that merely touches the same files
    is a lead to check, printed separately and labelled as such -- it is matched by
    filename, and a filename is evidence, not proof.
    """
    decisions = _read_optional_snapshot(ctx, decisions_path)
    for issue in _superseded_trailer_issues(decisions):
        print(f"WARN {issue}", file=sys.stderr)
    ids = {f.id for f in members}
    # Both hand-written directions: the decision naming the finding, and the finding
    # naming the decision in its `Governed-by:` field or anywhere in its prose.
    resolved, citation_issues = _citation_resolution(ledger, decisions)
    for issue in citation_issues:
        print(f"WARN {issue}", file=sys.stderr)
    governed_by = {
        decision_id
        for finding in members
        for decision_id in resolved.get(finding.id, set())
    }

    # The files the cluster is about. This is the only arm that fires without one side
    # already knowing the other exists -- see the note in `_print_related_decisions`.
    member_full: set[str] = set()
    member_bare: set[str] = set()
    for f in members:
        full, bare = source_file_keys(f.paths(ctx.workspace.root))
        member_full |= full
        member_bare |= bare
    member_files = (member_full, member_bare)
    has_files = bool(member_full or member_bare)

    binding: list[Decision] = []
    touching: list[tuple[Decision, set[str]]] = []
    for d in decisions.decisions:
        if d.governs & ids or d.id in governed_by:
            binding.append(d)
            continue
        if not has_files:
            continue
        shared = shared_source_files(source_file_keys(d.paths(ctx.workspace.root)), member_files)
        if shared:
            touching.append((d, shared))
    return RelatedDecisions(binding, touching)


def _print_related_decisions(related: RelatedDecisions) -> None:
    """Print the binding decisions, then the ones that only touch the same files."""

    def render(d: Decision, trailer: str = "") -> None:
        superseded = (
            f" (SUPERSEDED by {d.superseded_by} — read the replacement decisions)"
            if d.superseded_by
            else ""
        )
        print(f"  {d.id} — {d.question}{superseded}{trailer}")

    if related.binding:
        print("\nDECISIONS GOVERNING THIS CLUSTER — input, not open questions.")
        print(
            "Reversing one needs new evidence it did not consider, never a different opinion."
        )
        for d in related.binding:
            render(d)
    if related.touching:
        # `Governs:` and `Governed-by:` are hand-written cross-references, so they can
        # only connect a decision to a finding whose author already knew the decision
        # existed -- which is never true of the case that costs the most: a question
        # filed as open because its answer was recorded before the finding was written.
        # d-20260818-30 settled commit-time ref publication on 2026-08-18 and could not
        # name f-20260822-02, filed four days later; the filer set `Entry: build` for a
        # design question that was already closed, and the run spent 4.5 h on it.
        # Matching the files both sides name is what closes that hole.
        print("\nDECISIONS TOUCHING THE SAME FILES — read before treating any of this")
        print("as an open question. Matched by filename, so check the fit yourself.")
        for d, shared in related.touching:
            names = sorted(shared)[:SHARED_FILES_SHOWN]
            more = len(shared) - len(names)
            tail = f" (+{more} more)" if more else ""
            render(d, f"\n      shares {', '.join(names)}{tail}")


def _waiting_rows(findings: list[Finding]) -> list[tuple[str, str, str]]:
    """Leftover blocked rows: (id, slug, title)."""
    return [
        (f.id, f.blocked, f.title)
        for f in findings
        if f.status == "open" and classify_blocker(f.blocked) != BLOCKER_NONE
    ]


def _cluster_entry(members: list[Finding]) -> str:
    """The highest filed tier of a cluster."""
    return max(members, key=lambda f: ENTRY_RANK[f.entry]).entry


def _next_exclusion_keys(values: list[str]) -> set[tuple[str, str]]:
    """Parse repeatable cluster exclusions into canonical cluster keys."""
    keys: set[tuple[str, str]] = set()
    for value in values:
        kind, separator, name = value.partition(":")
        if not separator or kind not in {"root", "finding"} or not name:
            raise ValueError(
                "--exclude must be root:<slug> or finding:<id>, "
                f"not {value!r}"
            )
        if (kind == "root" and SLUG_RE.fullmatch(name) is None) or (
            kind == "finding" and ID_RE.fullmatch(name) is None
        ):
            raise ValueError(
                "--exclude must use a valid root slug or finding id, "
                f"not {value!r}"
            )
        keys.add((kind, name))
    return keys


def _next_json_payload(
    *,
    outcome: str,
    cluster_key: tuple[str, str] | None,
    entry: str | None,
    ids: list[str],
    waiting: list[tuple[str, str]],
    co_located: list[str] | None = None,
) -> dict[str, object]:
    """D4 next object. ``cluster_key.value`` is the same string the text line prints."""
    payload: dict[str, object] = {
        "outcome": outcome,
        "cluster_key": (
            {"by": cluster_key[0], "value": cluster_key[1]}
            if cluster_key is not None
            else None
        ),
        "entry": entry,
        "ids": ids,
        "waiting": [{"id": fid, "on": slug} for fid, slug in waiting],
    }
    if co_located is not None:
        payload["co_located"] = co_located
    return payload


def _co_located_singletons(
    root: Path,
    selected_key: tuple[str, str],
    selected_entry: str,
    selected_members: list[Finding],
    pickable: list[Finding],
    key_by_id: dict[str, tuple[str, str]],
) -> list[str] | None:
    """Find up to two older unrooted singletons sharing a full source path."""
    if selected_entry == "build":
        return None
    selected_full: set[str] = set()
    for finding in selected_members:
        full, _bare = source_file_keys(finding.paths(root))
        selected_full.update(full)
    if not selected_full:
        return []

    candidates: list[str] = []
    selected_files = (selected_full, set())
    for finding in pickable:
        if finding.root != "-" or finding.entry not in {"inline", "lens"}:
            continue
        key = key_by_id[finding.id]
        if key[0] != "finding" or key == selected_key:
            continue
        candidate_full, _candidate_bare = source_file_keys(finding.paths(root))
        if shared_source_files(selected_files, (candidate_full, set())):
            candidates.append(finding.id)
    return sorted(candidates, key=id_order)[:CO_LOCATED_MAX]


def _impact_joiners(
    root: Path,
    selected_key: tuple[str, str],
    members: list[Finding],
    cells: ImpactCells,
    excluded: set[tuple[str, str]],
    tooling_areas: Collection[str],
) -> list[str]:
    """Attach mechanical single-carrier cells sharing a full source path with the anchor."""
    anchor_full, _bare = source_file_keys(members[0].paths(root))
    candidates = []
    for key, candidate_members in cells.clusters:
        if key == selected_key or key in excluded or len(candidate_members) != 1:
            continue
        finding = candidate_members[0]
        if cells.entries[finding.id] not in {"inline", "lens"}:
            continue
        full, _bare = source_file_keys(finding.paths(root))
        if shared_source_files((anchor_full, set()), (full, set())):
            candidates.append(finding)
    candidates.sort(
        key=lambda f: (
            IMPACT_RANK.get(f.impact_class(tooling_areas)[0], IMPACT_RANK["unclassified"]),
            id_order(f.id),
        )
    )
    return [finding.id for finding in candidates]


def _next_with_pick_claims(
    ctx: CommandContext,
    args: argparse.Namespace, directory: Path, owner: tuple[int, int] | None,
    *, claim: bool,
) -> int:
    records, diagnostics = _pick_claim_records(directory, prune=claim)
    pick_claims = {
        fid: _pick_claim_reason(directory, fid, record)
        for fid, record in records.items() if not _pick_claim_is_own(record, owner)
    }
    selection: NextSelection | None = None
    try:
        selection = _select_next(ctx, args, pick_claims)
    except _NextRefused as exc:
        print(exc, file=sys.stderr)
    for diagnostic in diagnostics:
        print(diagnostic, file=sys.stderr)
    if selection is None:
        return 1
    # Claim first: a pick is announced only once its claims are on disk.
    if claim and selection.members:
        assert owner is not None
        ids = selection.offered_ids
        label = (os.environ.get("CLAUDE_CODE_SESSION_ID")
                 or os.environ.get("DRAIN_SESSION_ID") or "unknown")
        _write_pick_claims(directory, ids, owner, records, label)
        print(f"claimed {' '.join(ids)} for {label} pid {owner[0]}", file=sys.stderr)
    _render_next(selection, as_json=_json_requested(args))
    return 0


def cmd_next(ctx: CommandContext, args: argparse.Namespace) -> int:
    owner = _pick_owner_identity()
    claim = bool(getattr(args, "claim", False))
    if claim and owner is None:
        print("REFUSING: pick claim owner unresolved; set FINDINGS_CLAIM_OWNER_PID", file=sys.stderr)
        return 1
    directory = _pick_claim_directory(ctx.workspace.root)
    if claim:
        with _pick_claim_lock(directory):
            return _next_with_pick_claims(ctx, args, directory, owner, claim=True)
    return _next_with_pick_claims(ctx, args, directory, owner, claim=False)


def cmd_unclaim(ctx: CommandContext, args: argparse.Namespace) -> int:
    for fid in args.ids:
        if ID_RE.fullmatch(fid) is None:
            raise LedgerError(f"invalid pick claim id: {fid}")
    owner = _pick_owner_identity()
    directory = _pick_claim_directory(ctx.workspace.root)
    refused = False
    with _pick_claim_lock(directory):
        records, diagnostics = _pick_claim_records(directory, prune=True)
        for diagnostic in diagnostics:
            print(diagnostic, file=sys.stderr)
        for fid in dict.fromkeys(args.ids) or sorted(records):
            if fid not in records:
                continue
            if not _pick_claim_is_own(records[fid], owner):
                print(f"REFUSING: unclaim {fid}: {_pick_claim_reason(directory, fid, records[fid])}", file=sys.stderr)
                refused = True
                continue
            (directory / f"{fid}.json").unlink(missing_ok=True)
            del records[fid]
    return 1 if refused else 0


class _NextRefused(Exception):
    """`next` offers nothing. The message says why."""


@dataclass(frozen=True)
class NextSelection:
    """The cluster `next` offers, or no members and the findings that wait on a blocker."""

    cluster_key: tuple[str, str] | None = None
    entry: str | None = None
    reason: str = ""
    members: tuple[Finding, ...] = ()
    co_located: list[str] | None = None
    # Read only for the text form.
    related: RelatedDecisions | None = None
    waiting: tuple[tuple[str, str, str], ...] = ()

    @property
    def ids(self) -> list[str]:
        return [finding.id for finding in self.members]

    @property
    def offered_ids(self) -> list[str]:
        """The cluster and its co-located joiners, which one claim covers."""
        return list(dict.fromkeys(self.ids + (self.co_located or [])))


def _render_next(selection: NextSelection, *, as_json: bool) -> None:
    """Print a selection as text or as the one JSON object."""
    if as_json:
        if selection.members:
            outcome = NEXT_OUTCOME_CLUSTER
        else:
            outcome = NEXT_OUTCOME_BLOCKED_ONLY if selection.waiting else NEXT_OUTCOME_EMPTY
        _print_json(_next_json_payload(
            outcome=outcome,
            cluster_key=selection.cluster_key,
            entry=selection.entry,
            ids=selection.ids,
            waiting=[(fid, slug) for fid, slug, _title in selection.waiting],
            co_located=selection.co_located,
        ))
        return
    if selection.cluster_key is None:
        print("QUEUE EMPTY")
        for fid, slug, title in selection.waiting:
            print(f"  blocked: {fid} on {slug} — {title}")
        return
    print(f"CLUSTER {selection.cluster_key[1]}  entry={selection.entry}")
    print(f"WHY     {selection.reason}")
    print(f"IDS     {' '.join(selection.ids)}")
    if selection.co_located:
        print(f"CO-LOCATED {' '.join(selection.co_located)}")
    print()
    for f in selection.members:
        print(f.summary())
        print(f"    section: {f.section}")
    if selection.related is not None:
        _print_related_decisions(selection.related)


def _select_next(
    ctx: CommandContext,
    args: argparse.Namespace, pick_claims: Mapping[str, str]
) -> NextSelection:
    """Choose the pinned or the highest-ranked cluster, or raise _NextRefused.

    Nothing here writes to stdout. Warnings about the queue go to stderr as they are found.
    """
    ledger = _read_snapshot(ctx, args.ledger)
    findings, problems, vocabulary = ledger.parsed
    issues = validate(findings, problems, vocabulary)
    issues += _impact_class_issues(findings)
    if issues:
        raise _NextRefused("refusing to pick from an invalid ledger; run `check`")

    try:
        answers_claim, answers_claim_ids, answers_claim_kept = _standing_answers_claim(
            args.ledger.parent / "findings-answers"
        )
    except LedgerReadRefused:
        raise
    except LedgerError as exc:
        raise _NextRefused(f"refusing to pick while {exc}") from exc
    # The caller read the pick claims first: a closure is committed before its claim
    # is released, so this order cannot miss both.
    closures = _unpublished_closures(ctx.workspace.root, args.ledger, findings)
    held = {
        fid: f"closed on {ref}, not merged here" for fid, ref in closures.items()
    } | dict(pick_claims)
    cells = None
    tooling_areas = load_tooling_areas(ledger.lines, ledger.fence_states)
    exclude_tooling = getattr(args, "exclude_tooling", False)
    tooling_pin = args.pin if not getattr(args, "automatic_pin", False) else None
    excluded: set[tuple[str, str]] = set()
    if _impact_queue_enabled():
        cells = _impact_cells(
            findings,
            ctx.workspace.root,
            excluded_ids=set(answers_claim_ids) | set(held),
            tooling_areas=tooling_areas,
            exclude_tooling=exclude_tooling, tooling_pin=tooling_pin,
        )
        clusters, pickable, grouped, key_by_id = (
            cells.clusters, cells.pickable, cells.grouped, cells.key_by_id
        )
    else:
        clusters, pickable, grouped, key_by_id = _ranked_clusters(
            findings, excluded_ids=set(answers_claim_ids) | set(held),
            tooling_areas=tooling_areas, exclude_tooling=exclude_tooling,
            tooling_pin=tooling_pin,
        )

    if cells is not None or not args.pin:
        try:
            excluded = _next_exclusion_keys(list(getattr(args, "exclude", None) or []))
        except ValueError as exc:
            raise _NextRefused(f"invalid next filter: {exc}") from exc

    if args.pin:
        chosen = next((f for f in findings if f.id == args.pin), None)
        if chosen is None:
            raise _NextRefused(f"no finding with id {args.pin}")
        if args.pin in held:
            raise _NextRefused(f"{args.pin} is not pickable ({held[args.pin]})")
        if args.pin in answers_claim_ids:
            claim_reason = (
                "answers claim kept for manual repair"
                if answers_claim_kept
                else "finding is held by a standing answers claim"
            )
            raise _NextRefused(
                f"{args.pin} is not pickable ({claim_reason}: {answers_claim})"
            )
        if cells is not None and args.pin in cells.waiting_builds:
            build_member = cells.waiting_builds[args.pin]
            raise _NextRefused(
                f"{args.pin} is not pickable (waits on the design question of "
                f"{build_member.id} in root {chosen.root})"
            )
        if args.pin not in key_by_id:
            if exclude_tooling and getattr(args, "automatic_pin", False) and chosen.pickable:
                raise _NextRefused(f"{args.pin} is not pickable (excluded tooling)")
            raise _NextRefused(
                f"{args.pin} is not pickable (status={chosen.status}, "
                f"blocked={chosen.blocked})"
            )
        key = key_by_id[args.pin]
        members = grouped[key]
        reason = f"pinned: {args.pin}"
    else:
        for ref in dict.fromkeys(closures.values()):
            fids = " ".join(fid for fid, closing_ref in closures.items() if closing_ref == ref)
            print(
                f"NOTE not offered, closed on {ref} but not merged here: {fids}. "
                "Merge that branch, or delete it if it is abandoned",
                file=sys.stderr,
            )
        requested_entry = getattr(args, "entry", None)
        remaining: list[tuple[tuple[str, str], list[Finding]]] = []
        for candidate_key, candidate_members in clusters:
            effective_entry = _cluster_entry(candidate_members)
            if cells is not None:
                effective_entry = _impact_cell_entry(candidate_members, cells)
            if candidate_key in excluded:
                continue
            if requested_entry is not None and effective_entry != requested_entry:
                continue
            remaining.append((candidate_key, candidate_members))
        if not remaining:
            return NextSelection(waiting=tuple(_waiting_rows(findings)))
        key, members = remaining[0]
        kind, name = key
        reason = (
            f"root '{name}' ({len(members)} member(s)); roots first, then oldest ID"
            if kind == "root"
            else f"oldest pickable singleton '{name}'; no pickable roots remain"
        )

    entry = _cluster_entry(members)
    if cells is not None:
        entry = _impact_cell_entry(members, cells)
        co_located = _impact_joiners(
            ctx.workspace.root, key, members, cells, excluded, tooling_areas
        )
        impact, explicit = members[0].impact_class(tooling_areas)
        reason = (
            f"anchor {members[0].id}, impact {impact} "
            f"({'explicit' if explicit else 'derived'}), cell {key[0]}:{key[1]}"
        )
        if members[0].id in cells.escalations:
            shared_path, lineage_ids = cells.escalations[members[0].id]
            reason += (
                f". Follow-up escalation to build: design review of {shared_path}, "
                f"lineage {' '.join(lineage_ids)}"
            )
    else:
        co_located = _co_located_singletons(
            ctx.workspace.root, key, entry, members, pickable, key_by_id
        )
    return NextSelection(
        cluster_key=key,
        entry=entry,
        reason=reason,
        members=tuple(members),
        co_located=co_located,
        related=(
            None if _json_requested(args)
            else _related_decisions(ctx, members, args.decisions, ledger)
        ),
    )


def cmd_related(ctx: CommandContext, args: argparse.Namespace) -> int:
    findings, problems, vocabulary = _read_snapshot(ctx, args.ledger).parsed
    _warn_problems(validate(findings, problems, vocabulary), "related")
    _warn_pending_inbox(args.inbox)
    wanted = set(args.file or [])
    wanted_files = source_file_keys(wanted)
    hits: list[tuple[str, Finding]] = []
    for f in findings:
        if args.area and f.area == args.area:
            hits.append(("same area", f))
            continue
        paths = f.paths(ctx.workspace.root)
        shared = paths & wanted or shared_source_files(
            source_file_keys(paths), wanted_files
        )
        if shared:
            hits.append((f"shares {sorted(shared)[0]}", f))
    if not hits:
        print("(no related findings — this looks new)")
        return 0
    print(
        "Check these before filing; reuse a Root only for an evidenced shared cause, "
        "not merely a shared area or file. Name the related finding in the report."
    )
    print(
        "If its Root is `-`, the slug cannot carry the relation; name that finding "
        "in the new entry body instead."
    )
    print("Handled ones matter too: they carry the decision already made.\n")
    for why, f in hits:
        print(f"[{why}] {f.summary()}")
    return 0


def cmd_decisions(ctx: CommandContext, args: argparse.Namespace) -> int:
    """Print human-facing blockers.

    Optionally restricted to ``args.ids``.

    This is a read-only lookup and does not send notifications or change state.
    """
    findings, problems, vocabulary = _read_snapshot(ctx, args.ledger).parsed
    issues = validate(findings, problems, vocabulary)
    _warn_problems(issues, "decisions")
    if issues:
        # `validate` seeds `issues` with the parse problems, so they are a subset
        # of the count, never a second set beside it. They are diagnostics, not
        # entries: one entry can yield several, and a readable one can yield some.
        parse_detail = (
            f", {len(problems)} of them from parsing" if problems else ""
        )
        print(
            f"WARNING decisions found {len(issues)} validation problem(s)"
            f"{parse_detail}. Run `findings.py check`."
        )
    buckets = summary_buckets(findings)
    buckets, answered = _answered_summary(buckets, args.answers)
    waiting = list(buckets.product)
    preconditions = list(buckets.preconditions)
    if args.ids:
        # Apply one requested id set consistently to each printed class.
        wanted = set(args.ids)
        waiting = [f for f in waiting if f.id in wanted]
        preconditions = [f for f in preconditions if f.id in wanted]
        answered = [row for row in answered if row["id"] in wanted]
    if not waiting and not preconditions and not answered:
        if not issues:
            print("No decisions are waiting on you.")
        return 0

    # `waiting` is exactly the stored product bucket, so the brief list is it.
    product = waiting
    if product:
        print(f"{len(product)} product decision(s) waiting on you.\n")
    for f in product:
        print(f"{f.id} — {f.title}")
        print(f"  area={f.area}  entry={f.entry}  ledger line {f.line}")
        # The brief runs from the **Decision:** bullet to the end of the entry;
        # that placement is the contract, so everything after it is part of it.
        brief_started = False
        for line in _unfenced_body(f).splitlines():
            if not brief_started and DECISION_BRIEF_RE.search(line):
                brief_started = True
            if brief_started:
                print(f"  {line}" if line.strip() else "")
        if not brief_started:
            print("  (no **Decision:** brief — `check` will flag this)")
        print()
    if preconditions:
        print(f"{len(preconditions)} precondition(s) waiting on you.\n")
        print("WHAT MUST BECOME TRUE")
        for f in preconditions:
            print(f"{f.id} — {f.title}")
            # The slug IS the precondition -- it is the only place the entry says
            # what must become true. Printing the title and `Where` without it
            # told the reader to "clear this precondition" while naming none of them:
            # `felix-sentry-permission` read as an unexplained instruction to go
            # fix something in a file path.
            print(f"  waits on: {f.blocked}")
            where_lines = [
                line
                for line in _unfenced_body(f).splitlines()
                if line.lstrip().startswith("* **Where:**")
            ]
            for line in where_lines:
                print(f"  {line}")
            if not where_lines:
                print("  * **Where:** (not stated)")
            print("  No answer is requested; clear this precondition.")
            print()
    if answered:
        _render_answered_text(answered)
    if waiting:
        print(
            "To answer: run the /decide skill in any terminal, during a drain or not."
        )
    if preconditions:
        print("To clear: make the listed precondition true; no answer is needed.")
    return 0


# ==== src/findings/answers.py: Publish answers and apply them to the parked findings.

def _probe_answers_spool(spool: Path) -> None:
    """Raise when an answers spool exists but cannot be consumed safely."""
    try:
        spool_mode = os.lstat(spool).st_mode
    except FileNotFoundError as exc:
        if _entry_state(spool) != _ENTRY_BROKEN:
            return
        errno_name = _errno_name(exc)
        raise LedgerError(
            f"could not inspect answers spool {spool} ({errno_name}): {exc}"
        ) from exc
    except OSError as exc:
        errno_name = _errno_name(exc)
        raise LedgerError(
            f"could not inspect answers spool {spool} ({errno_name}): {exc}"
        ) from exc
    if not stat.S_ISDIR(spool_mode):
        raise LedgerError(
            f"answers spool {spool} exists but is not a directory; an answer "
            "written there will never be read"
        )
    try:
        with os.scandir(spool) as entries:
            next(entries, None)
    except OSError as exc:
        errno_name = _errno_name(exc)
        raise LedgerError(
            f"could not enumerate answers spool {spool} ({errno_name}): {exc}"
        ) from exc


def _refuse_unapplied_answers(spool: Path) -> None:
    """Refuse answer consumption while quarantined answers need resolution."""
    unapplied = sorted(spool.glob("*.unapplied"))
    if unapplied:
        names = ", ".join(path.name for path in unapplied)
        raise LedgerError(
            f"answers spool {spool} contains unapplied answer file(s): {names}; "
            "resolve them before applying more answers"
        )


def _answer_ids_in_path(path: Path) -> set[str]:
    """Read answer ids from one spool or claim file for duplicate detection."""
    try:
        text = path.read_text(encoding="utf-8")
    except (OSError, UnicodeError):
        return set()
    lines = text.splitlines()
    states = _fence_mask(lines)
    return {
        match.group("id")
        for line, state in zip(lines, states, strict=True)
        if state is FenceState.OUTSIDE
        and (match := ANSWER_ID_RE.match(line)) is not None
    }


def _answer_target_finding(ctx: CommandContext, ledger: Path, identifier: str) -> Finding:
    findings, problems, vocabulary = _read_snapshot(ctx, ledger).parsed
    issues = validate(findings, problems, vocabulary)
    if issues:
        raise LedgerError(
            f"the findings ledger does not validate: {'; '.join(issues)}"
        )
    target = next((finding for finding in findings if finding.id == identifier), None)
    if target is None:
        raise LedgerError(f"finding id {identifier} is not present in the ledger")
    return target


def _single_line(text: str) -> str:
    """Fold line breaks to spaces: an answer is one bullet, and a raw line break ends it."""
    return " ".join(line.strip() for line in text.splitlines() if line.strip())


def _cmd_answer(ctx: CommandContext, args: argparse.Namespace) -> int:
    """Publish one authenticated answer without touching either ledger."""
    target = _answer_target_finding(ctx, args.ledger, args.id)
    blocker_class = classify_blocker(target.blocked)
    actor = _single_line(str(getattr(args, "actor", "")))
    reason = _single_line(str(getattr(args, "reason", "")))
    decision = getattr(args, "decision", None)
    if not actor:
        raise LedgerError("--actor is required")
    if blocker_class == BLOCKER_ANSWERABLE:
        if not isinstance(decision, str) or not decision.strip():
            raise LedgerError("human-decision answers require --decision")
        choice = _single_line(decision)
    else:
        raise LedgerError(
            f"finding {target.id} is not answerable (blocker={target.blocked})"
        )
    if not reason:
        reason = "Answer recorded through the findings answer route."
    answer = (
        f"* **ID:** {target.id}\n\n"
        f"* **Decision made:** {choice} — {actor}: {reason}\n"
    )
    spool: Path = args.answers
    claim = spool.with_name(f"{spool.name}.claim")
    with _publish_lock(publish_lock_path(spool)):
        spool.mkdir(parents=True, exist_ok=True)
        candidates = list(spool.glob("*.md")) + list(spool.glob(".*.part"))
        if _entry_exists(claim, directory=True):
            if not claim.is_dir():
                raise LedgerError(
                    f"answers claim {claim} exists but is not a directory"
                )
            candidates += list(claim.glob("*.md"))
        for path in candidates:
            if target.id in _answer_ids_in_path(path):
                raise LedgerError(
                    f"finding {target.id} already has an answer in {path}; "
                    "refusing a duplicate decision answer"
                )
        part = spool / f".{_publish_stamp()}-{_unique_suffix()}.part"
        candidate = spool / f"{_publish_stamp()}-{_unique_suffix()}.md"
        _atomic_write(part, answer, durable_directory=True)
        try:
            os.link(part, candidate)
            _fsync_directory(spool)
        except OSError as exc:
            raise LedgerError(f"could not publish answer to {spool}: {exc}") from exc
        finally:
            part.unlink(missing_ok=True)
        _fsync_directory(spool)
    print(f"published answer for {target.id}: {candidate}")
    return 0


def cmd_answer(ctx: CommandContext, args: argparse.Namespace) -> int:
    """CLI answer wrapper with a typed usage/refusal status."""
    try:
        return _cmd_answer(ctx, args)
    except LedgerReadRefused:
        raise
    except (LedgerError, OSError, UnicodeError) as exc:
        print(f"FAIL {exc}", file=sys.stderr)
        return 2


@dataclass(frozen=True)
class _Answer:
    """One claimed answer file: the finding it answers and its decision bullet."""

    path: Path
    id: str
    bullet: list[str]


@dataclass(frozen=True)
class _WaitingAnswer:
    """An answer whose finding waits for it, and the effect it will have there."""

    answer: _Answer
    blocked: str
    header_index: int
    header: str
    # The line of the ledger before which the evidence goes.
    end: int
    effect: AnswerExpectation

    def record(self) -> dict[str, object]:
        """The entry of this answer's file in the claim intent."""
        return {
            "id": self.answer.id,
            "blocked": self.blocked,
            "status": self.effect.status,
            "kind": self.effect.kind,
            "evidence": list(self.effect.evidence),
            "previous_occurrences": self.effect.previous_occurrences,
            "previous_line_occurrences": self.effect.previous_line_occurrences,
        }


@dataclass(frozen=True)
class _AnswerBatch:
    """What each readable answer of a batch means for the ledger."""

    waiting: list[_WaitingAnswer]
    already_applied: list[_Answer]
    # Answers to a finding that waits on no decision, with where they are set aside.
    misplaced: list[tuple[_Answer, Path]]


@dataclass(frozen=True)
class _AppliedAnswers:
    """What `apply-answers` reports."""

    applied: list[str]
    skipped: list[str]
    any_misplaced: bool


def _refuse_dirty_ledger(root: Path, ledger: Path) -> None:
    """Refuse to fold foreign uncommitted bytes into the answer commit."""
    root = root.resolve()
    ledger_relative = _repo_relative(_resolved_repo_path(ledger), root)
    dirty_probe = _git_for_ledger(
        root, "diff", "--quiet", "HEAD", "--", ledger_relative
    )
    if dirty_probe.returncode == 1:
        raise LedgerDirtyError(
            f"ledger dirty against HEAD: {_resolved_repo_path(ledger)}; "
            "commit or discard that change before applying answers"
        )
    if dirty_probe.returncode != 0:
        raise LedgerError(
            "could not inspect ledger dirt against HEAD: "
            + _git_failure_detail(dirty_probe)
        )


def _claim_answers(
    ctx: CommandContext,
    ledger: Path, spool: Path, claim: Path, decisions: Path, mode: str
) -> list[Path]:
    """Settle a leftover claim, then claim every published answer."""
    with _publish_lock(publish_lock_path(spool)):
        _refuse_unapplied_answers(spool)
        if not _adopt_orphan_parts(spool):
            raise LedgerError(
                f"could not adopt every orphan in answers spool {spool}"
            )
        if claim.exists():
            intent = _read_answers_claim_intent(claim, strict=mode == "deferred")
            replay = True
            if intent is not None and intent.phase == "prepared":
                if intent.files is None:
                    raise LedgerError(
                        _answers_legacy_intent_message(
                            claim.resolve(), spool.resolve(), ledger.resolve(), mode
                        )
                    )
                reconciliation = _reconcile_answers_claim(
                    ctx, claim, spool, ledger, decisions, mode
                )
                replay = mode != "deferred" and reconciliation.replay
            if replay:
                _recover_answers_claim(ctx, claim, spool)
        existing = sorted(claim.glob("*.md")) if claim.exists() else []
        published = claim_spool(ctx, spool, claim, into_existing=claim.exists())
    if published is None:
        raise LedgerError(
            f"a previously refused answers batch is still unresolved: {claim}"
        )
    return sorted(existing + published)


def _finish_empty_claim(ctx: CommandContext, claim: Path, spool: Path, mode: str) -> None:
    """Finish a quarantine that crashed between its last move and the cleanup."""
    if not claim.exists():
        return
    intent = _read_answers_claim_intent(claim, strict=mode == "deferred")
    if (
        intent is not None
        and intent.phase == "prepared"
        and intent.quarantined
        and not list(claim.glob("*.md"))
    ):
        release_spool(ctx, claim, spool, [], publish_locked=False)


def _read_answers(claimed: list[Path]) -> tuple[list[_Answer], dict[str, str]]:
    """Parse the claimed files. An unreadable one is named with its reason instead."""
    answers: list[_Answer] = []
    unreadable: dict[str, str] = {}
    for path in claimed:
        try:
            parsed = _parse_answer_file(path)
        except (OSError, UnicodeError):
            unreadable[path.name] = "unreadable"
            continue
        if parsed is None:
            raise LedgerError(
                f"{path.name} needs exactly one finding id and one "
                f"'{DECIDED_MARKER}' bullet"
            )
        answers.append(_Answer(path, *parsed))
    paths_by_id: dict[str, list[str]] = {}
    for answer in answers:
        paths_by_id.setdefault(answer.id, []).append(answer.path.name)
    if duplicates := [
        f"{identifier}: {', '.join(names)}"
        for identifier, names in paths_by_id.items() if len(names) > 1
    ]:
        raise LedgerError(f"duplicate answer id(s) in batch: {'; '.join(duplicates)}")
    return answers, unreadable


def _judge_answers(
    ledger: LedgerSnapshot, spool: Path, answers: list[_Answer]
) -> _AnswerBatch:
    """Match each answer to its finding. Changes nothing."""
    batch = _AnswerBatch([], [], [])
    lines = list(ledger.lines)
    spans = _answer_target_spans(
        lines, ledger.fence_states, {answer.id for answer in answers}
    )
    for answer in answers:
        target = spans.get(answer.id)
        if target is None:
            raise LedgerError(
                f"{answer.path.name} answers {answer.id}, which is not in the ledger"
            )
        header_index, end, header_match = target
        blocked = header_match.group("blocked")
        if classify_blocker(blocked) == BLOCKER_ANSWERABLE:
            body = [
                lines[index]
                for index in range(header_index + 1, end)
                if ledger.fence_states[index] is FenceState.OUTSIDE
            ]
            header = lines[header_index].replace(
                f"**Blocked:** {blocked}", "**Blocked:** none"
            )
            updated = HEADER_RE.match(header)
            assert updated is not None
            batch.waiting.append(_WaitingAnswer(
                answer, blocked, header_index, header, end,
                AnswerExpectation(
                    status=updated.group("status"),
                    blocked=updated.group("blocked"),
                    evidence=tuple(answer.bullet),
                    previous_occurrences=_contiguous_occurrences(
                        body, tuple(answer.bullet)
                    ),
                    previous_line_occurrences={
                        line: body.count(line) for line in set(answer.bullet)
                    },
                ),
            ))
            continue
        if answer.bullet in _decision_bullets(
            lines, ledger.fence_states, header_index + 1, end
        ):
            batch.already_applied.append(answer)
            continue
        destination = spool / answer.path.with_suffix(".unapplied").name
        if destination.exists():
            raise LedgerError(
                f"cannot quarantine {answer.path.name}: destination "
                f"{destination} already exists"
            )
        batch.misplaced.append((answer, destination))
    return batch


def _answered_ledger(ledger: LedgerSnapshot, waiting: list[_WaitingAnswer]) -> str:
    """The ledger text with every waiting answer folded in."""
    replaced = {item.header_index: item.header for item in waiting}
    receipts_by_id: dict[str, list[LedgerMeta]] = {item.answer.id: [] for item in waiting}
    if waiting:
        for meta in ledger.metadata_scan[0]:
            if (
                meta.data.get("kind") == MUTATION_RECEIPT_KIND
                and meta.data.get("command") in {"close", "set-header"}
                and meta.data.get("target") in receipts_by_id
            ):
                receipts_by_id[cast(str, meta.data["target"])].append(meta)
    for item in waiting:
        replaced.update(_close_receipt_updates(
            ledger.text, item.answer.id, item.header, ledger.path,
            close_receipts=receipts_by_id[item.answer.id],
        ))
    evidence_before = {item.end: item.effect.evidence for item in waiting}
    result: list[str] = []
    for index, line in enumerate(ledger.lines):
        result.extend(evidence_before.get(index, ()))
        result.append(replaced.get(index, line))
    result.extend(evidence_before.get(len(ledger.lines), ()))
    return _with_final_newline(ledger.text, result)


def _set_aside_answers(batch: _AnswerBatch) -> list[str]:
    """Consume the applied answers and preserve the misplaced ones, with a note for each."""
    notes: list[str] = []
    for answer in batch.already_applied:
        answer.path.unlink()
        notes.append(f"{answer.id} (already applied; consumed {answer.path.name})")
    for answer, destination in batch.misplaced:
        os.rename(answer.path, destination)
        notes.append(
            f"{answer.id} (not waiting on a decision; preserved {destination.name})"
        )
    return notes


def _persist_answers_claim(
    ctx: CommandContext,
    claim: Path,
    spool: Path,
    claimed: list[Path],
    waiting: list[_WaitingAnswer],
    unreadable: dict[str, str],
    *,
    strict: bool,
) -> None:
    """Record the effect of every answer, then move the unreadable files away."""
    existing = _read_answers_claim_intent(claim, strict=strict)
    files = dict(existing.files or {}) if existing is not None else {}
    files.update({item.answer.path.name: item.record() for item in waiting})
    quarantined = {
        **(existing.quarantined if existing is not None else {}), **unreadable,
    }
    for name in quarantined:
        # The unreadable file has no trustworthy bytes from which to
        # recover an id.  Keep a schema-marked tombstone in ``files``;
        # prepared claims already carry their real per-file record.
        files.setdefault(name, {"id": None, "kind": "quarantine"})
    intent = AnswersClaimIntent(
        phase="prepared",
        claimed=tuple(claimed),
        ids=sorted({
            cast(str, record["id"])
            for record in files.values() if isinstance(record.get("id"), str)
        }),
        files=files,
        quarantined=quarantined,
    )
    _save_claim_intent(ctx, claim, intent)
    if quarantined:
        with _publish_lock(publish_lock_path(spool)):
            _quarantine_claim_files(ctx, claim, spool, intent)


def _apply_answer_batch(
    ctx: CommandContext,
    ledger: Path,
    spool: Path,
    claim: Path,
    decisions: Path,
    *,
    mode: str,
    require_clean: bool,
) -> _AppliedAnswers:
    """Claim, judge, persist, write and release one batch under the ledger lock."""
    target = _canonical_ledger_path(ledger)
    with _ledger_mutation_scope(ctx, target) as text:
        kept_ids = _manual_repair_answers_claim_ids(spool)
        if kept_ids:
            raise ManualRepairAnswersClaimError(kept_ids)
        if require_clean:
            # Under the writer lock and before anything is claimed or settled, so
            # no foreign bytes arrive between this probe and the mutation.
            _refuse_dirty_ledger(ctx.workspace.root, ledger)
        before = LedgerSnapshot(ledger, text)
        issues = _validate_snapshot(before)
        if issues:
            raise LedgerError(
                f"the working ledger does not validate: {'; '.join(issues)}; "
                f"nothing in {spool} or {claim} was touched — repair it first"
            )
        claimed = _claim_answers(ctx, ledger, spool, claim, decisions, mode)
        if not claimed:
            _finish_empty_claim(ctx, claim, spool, mode)
            # Writes nothing, but refuses if the ledger changed since it was read.
            _write_validated(ctx, target, text, text)
            return _AppliedAnswers([], [], False)
        answers, unreadable = _read_answers(claimed)
        batch = _judge_answers(before, spool, answers)
        candidate = _answered_ledger(before, batch.waiting)

        skipped = _set_aside_answers(batch)
        effects = {item.answer.id: item.effect for item in batch.waiting}
        if effects:
            _register_ledger_commit(
                ctx,
                f"docs(findings): apply answers for {' '.join(effects)}",
                effects,
                _answers_postcondition(effects),
            )
        if effects or unreadable:
            _persist_answers_claim(
                ctx, claim, spool, claimed, batch.waiting, unreadable,
                strict=mode == "deferred",
            )
            if mode == "deferred" and ctx.intent is not None:
                ctx.intent.claim = claim
                ctx.intent.finalize = lambda: _finalize_claim(
                    ctx, claim, spool, ledger, decisions, "deferred",
                    _finalize_answers_claim_locked,
                )
        _write_validated(ctx, target, text, candidate)
        # A deferred claim that holds an effect is released by the commit that proves it.
        if mode != "deferred" or not effects:
            release_spool(ctx, claim, spool, claimed)
        return _AppliedAnswers(list(effects), skipped, bool(batch.misplaced))


def _report_kept_claim(ids: Collection[str]) -> int:
    print(
        "FAIL answers claim kept for manual repair: " + ",".join(ids),
        file=sys.stderr,
    )
    return MANUAL_REPAIR_RETURN_CODE


def cmd_apply_answers(ctx: CommandContext, args: argparse.Namespace) -> int:
    """Fold answers into the ledger through one locked mutation."""
    spool: Path = args.answers
    try:
        kept_ids = _manual_repair_answers_claim_ids(spool)
    except LedgerReadRefused:
        raise
    except LedgerError as exc:
        print(f"FAIL {exc}", file=sys.stderr)
        return 1
    if kept_ids:
        return _report_kept_claim(kept_ids)

    hold_consumer_lock = bool(getattr(args, "hold_consumer_lock", False))
    if hold_consumer_lock:
        consumer_fd, consumer_lock, consumer_error = _try_consumer_lock(ctx, args.ledger)
        if consumer_error is not None:
            print(f"FAIL {consumer_error.message}", file=sys.stderr)
            return 2
        if consumer_fd is None:
            print(
                f"consumer lock {consumer_lock} is held by the drain; retry after it "
                "finishes",
                file=sys.stderr,
            )
            return 75
        ctx.consumer_lock_fd = consumer_fd
    claim = spool.with_name(f"{spool.name}.claim")
    decisions = _args_decisions(args)
    # Before the deferred preconditions, which commit pending ledger dirt.
    _refuse_controller_export_at(args.ledger, "apply-answers")
    mode = _claim_finalisation_mode(
        ctx, args.ledger, merge_without_intent=ctx.intent is None
    )
    if mode == "deferred":
        _deferred_preconditions(ctx, args.ledger, decisions)
        if (
            not hold_consumer_lock
            and ctx.intent is not None
            and os.environ.get(LEDGER_COMMIT_ENV) != "0"
        ):
            _settle_pending_ledger_dirt(ctx, ctx.intent)
    # Check the leftover claim first. A refused batch normally leaves the spool
    # empty, so testing for an empty or absent spool first would hide the stop
    # signal that says answers are stranded outside the ledger.
    if not _entry_exists(claim, directory=True):
        _probe_answers_spool(spool)
    try:
        outcome = _apply_answer_batch(
            ctx, args.ledger, spool, claim, decisions,
            mode=mode, require_clean=hold_consumer_lock,
        )
    except KeptAnswersClaimError as exc:
        try:
            with _publish_lock(publish_lock_path(spool)):
                _mark_answers_claim_manual_repair(ctx, claim, exc.ids)
        except LedgerReadRefused:
            raise
        except (LedgerError, OSError, UnicodeError) as mark_exc:
            print(
                f"FAIL {claim}: could not record manual-repair state: {mark_exc}",
                file=sys.stderr,
            )
            return 1
        return _report_kept_claim(exc.ids)
    except ManualRepairAnswersClaimError as exc:
        return _report_kept_claim(exc.ids)
    if outcome.applied:
        print(f"applied {len(outcome.applied)} decision(s): {', '.join(outcome.applied)}")
    for note in outcome.skipped:
        print(f"skipped {note}")
    return 1 if outcome.any_misplaced else 0


# ==== src/findings/edit.py: The commands that change one entry: headers, notes, decisions and trailers.

def _read_mutation_input(path: Path) -> tuple[bytes, str]:
    """Read exact input bytes and decode UTF-8 without normalising newlines."""
    try:
        raw = path.read_bytes()
        return raw, raw.decode("utf-8")
    except (OSError, UnicodeError) as exc:
        raise LedgerError(f"could not read input file {path}: {exc}") from exc


def _answerable_header_change_refusal(
    findings: list[Finding],
    finding_id: str,
    *,
    blocked: str | None,
    status: str | None,
) -> str | None:
    """Refuse a set-header change that would bypass an answerable blocker."""
    target = next((finding for finding in findings if finding.id == finding_id), None)
    if target is None:
        return None
    if target.blocked not in ANSWERABLE_BLOCKERS:
        return None
    blocked_change = blocked is not None and blocked not in ANSWERABLE_BLOCKERS
    status_close = status in {"handled", "rejected"}
    if not (blocked_change or status_close):
        return None
    return (
        f"cannot clear answerable blocker {target.blocked} with set-header; "
        "answer it through /decide"
    )


def _raise_to_build_refusal(
    findings: list[Finding], finding_id: str, *, entry: str | None
) -> str | None:
    """Refuse a pickup raise to `build` on an entry that names no open question.

    The same gate as filing, at the other door. Use `set-header --entry build
    --note-file FILE` to supply the `**Open question:**` bullet with the raise.
    Lowering a tier is never gated by this.
    """
    if entry != "build":
        return None
    for finding in findings:
        if finding.id != finding_id:
            continue
        if finding.entry == "build":
            return None
        if OPEN_QUESTION_RE.search(_unfenced_body(finding)):
            return None
        return (
            OPEN_QUESTION_REFUSAL.format(where=finding_id)
            + " Supply that bullet with --note-file when setting the header."
        )
    return None


def cmd_set_header(ctx: CommandContext, args: argparse.Namespace) -> int:
    """Update selected fields on one real finding header under the ledger lock."""
    findings, _problems, _vocabulary = _read_snapshot(ctx, args.ledger).parsed
    refusal = _answerable_header_change_refusal(
        findings,
        args.id,
        blocked=args.blocked,
        status=args.status,
    )
    if refusal is not None:
        print(refusal, file=sys.stderr)
        return 1

    note_path = getattr(args, "note_file", None)
    raise_refusal = (
        _raise_to_build_refusal(findings, args.id, entry=args.entry)
        if note_path is None else None
    )
    if raise_refusal is not None:
        print(raise_refusal, file=sys.stderr)
        return 1

    changes = {
        "Status": args.status,
        "Blocked": args.blocked,
        "Root": args.root,
        "Entry": args.entry,
    }
    expected_header = {
        field.lower(): value
        for field, value in changes.items()
        if value is not None
    }
    _register_ledger_commit(
        ctx,
        f"docs(findings): set header for {args.id}",
        [args.id],
        _finding_header_postcondition(args.id, expected_header),
    )

    def build(text: str) -> str:
        current_findings, _problems, _vocabulary = parse(args.ledger, text=text)
        current_refusal = _answerable_header_change_refusal(
            current_findings,
            args.id,
            blocked=args.blocked,
            status=args.status,
        )
        if current_refusal is not None:
            raise LedgerError(current_refusal)
        current_raise_refusal = _raise_to_build_refusal(
            current_findings, args.id, entry=args.entry
        )
        if current_raise_refusal is not None:
            raise LedgerError(current_raise_refusal)
        lines, index = _locate_finding_header(text, args.id)
        line = lines[index]
        for header_field, value in changes.items():
            if value is None:
                continue
            checked = _checked_header_value(header_field, value)
            pattern = rf"(\*\*{header_field}:\*\* )\S+"
            match = re.search(pattern, line)
            if match is None:
                raise LedgerError(
                    f"header for {args.id} carries no {header_field} field to update"
                )
            line = (
                line[: match.start()] + match.group(1) + checked + line[match.end() :]
            )
        lines[index] = line
        for receipt_line, refreshed in _close_receipt_updates(
            text, args.id, line, args.ledger
        ).items():
            lines[receipt_line] = refreshed
        return _with_final_newline(text, lines)

    if note_path is not None:
        return _mutate_finding_note(
            ctx, args, command="set-header", note_path=note_path,
            header_mutation=build,
            header_changes={
                field: value for field, value in changes.items() if value is not None
            },
        )
    _locked_ledger_mutation(ctx, args.ledger, build)
    if args.status in {"handled", "rejected"}:
        append_drain_breadcrumb(f"step 10 finding closed {args.id}", args.status)
    print(f"updated header for {args.id}{_written_ledger_suffix(args.ledger)}")
    return 0


def _annotation_refusal(annotation: str, target: Finding, source: Path) -> str | None:
    """Describe an unfenced annotation line that must not enter the ledger."""
    lines = annotation.splitlines()
    fence_states = _fence_mask(lines)
    for line, fence_state in zip(lines, fence_states, strict=True):
        if fence_state is not FenceState.OUTSIDE:
            continue

        if _effective_follow_up_enabled() and EFFECTIVE_FOLLOW_UP_MARKER_RE.match(line):
            directive = EFFECTIVE_FOLLOW_UP_RE.fullmatch(line)
            if directive is None or _effective_follow_up_ids(directive.group("ids")) is None:
                return (
                    f"{source} contains a malformed Effective Follow-up of directive. "
                    "Use '* **Effective Follow-up of:** -' to clear ancestry or a "
                    "comma-separated list of f-YYYYMMDD-nn ids to replace it."
                )

        if _has_ledger_meta_comment(line):
            return (
                f"{source} contains reserved ledger-meta syntax; refusing it "
                "because mutation inputs cannot supply ledger metadata"
            )

        if line.startswith("# "):
            boundary = "a top-level '# ' heading"
        elif line.startswith("## "):
            boundary = "a '## ' date-section heading"
        elif line.startswith(ENTRY_MARKER):
            boundary = "an '### ' finding heading"
        elif HRULE_RE.match(line):
            boundary = "a thematic break matching HRULE_RE"
        else:
            boundary = None
        if boundary is not None:
            return (
                f"{source} contains an unfenced {boundary}; refusing it because it "
                "would restructure the ledger. Put quoted structure inside a fenced "
                "block instead."
            )

        marker = _answer_evidence_marker(line)
        if marker is not None:
            return (
                f"{source} contains unfenced '{marker}' answer evidence; refusing it "
                "because annotate cannot forge a human's answer. Only apply-answers "
                "may write it."
            )
    return None


def _needs_blank_before_block(
    lines: list[str], insertion: int, block: list[str]
) -> bool:
    """Whether a block appended at `insertion` must be separated by a blank line.

    Two commands append into an entry — `annotate` and `set-trailer` — and both
    need this answer, so it is asked once. Without a blank line a block joins the
    paragraph above it and renders as part of it; every hand-written closure note
    in the ledger has the blank line, and `annotate` was silently producing a
    different shape than the file's own convention until it got one.

    The exception is one list item landing after another: a blank line there makes
    the whole list LOOSE, so every existing item grows a paragraph gap. **A wrapped
    bullet's continuation counts as being inside the list.** The decisions ledger
    holds such a bullet (`d-20260904-20`, whose `Decided by` runs to a second,
    indented line), and reading only the immediately preceding line would call it a
    paragraph and loosen the list it belongs to.
    """
    if insertion <= 0 or not block or not block[0].strip():
        return False
    previous = lines[insertion - 1]
    if not previous.strip():
        return False
    if not BULLET_LINE_RE.match(block[0]):
        return True
    index = insertion - 1
    while index > 0 and CONTINUATION_LINE_RE.match(lines[index]):
        index -= 1
    return not BULLET_LINE_RE.match(lines[index])


def _mutate_finding_note(
    ctx: CommandContext,
    args: argparse.Namespace,
    *,
    command: Literal["annotate", "close", "set-header"],
    note_path: Path,
    status: str | None = None,
    header_mutation: Callable[[str], str] | None = None,
    header_changes: dict[str, str] | None = None,
) -> int:
    """Append a validated note, optionally changing the same entry's header."""
    if status is not None:
        findings, _problems, _vocabulary = _read_snapshot(ctx, args.ledger).parsed
        refusal = _answerable_header_change_refusal(
            findings, args.id, blocked=None, status=status
        )
        if refusal is not None:
            print(refusal, file=sys.stderr)
            return 1

    raw_note, note = _read_mutation_input(note_path)
    if not any(line.strip() for line in note.splitlines()):
        raise LedgerError(f"{note_path} contains no content to annotate")
    request = _mutation_request(
        command, args.id, raw_note, None, getattr(args, "request_id", None),
        header_changes=header_changes,
    )

    def build(
        text: str,
    ) -> tuple[str, list[str], list[str]] | tuple[
        str, list[str], list[str], dict[str, object]
    ]:
        lines, index = _locate_finding_header(text, args.id)
        findings, _problems, _vocabulary = parse(args.ledger, text=text)
        target = next((finding for finding in findings if finding.id == args.id), None)
        if target is None:
            raise LedgerError(f"finding id {args.id} is not present in the ledger")
        if status is not None:
            refusal = _answerable_header_change_refusal(
                findings, args.id, blocked=None, status=status
            )
            if refusal is not None:
                raise LedgerError(refusal)
        refusal = _annotation_refusal(note, target, note_path)
        if refusal is not None:
            raise LedgerError(refusal)
        closing_status = (
            header_changes.get("Status") if header_changes is not None else status
        )
        if (
            closing_status == "handled"
            and "Still open" in _unfenced_text(note)
        ):
            raise LedgerError(
                f"{args.id} (line {target.line}): status is 'handled' but the "
                "closing note still says 'Still open' — "
                "split the open part into its own finding"
            )

        header_line: str | None = None
        if status is not None:
            header_line = lines[index]
            status_match = re.search(r"(\*\*Status:\*\* )\S+", header_line)
            if status_match is None:
                raise LedgerError(
                    f"header for {args.id} carries no Status field to update"
                )
            header_line = (
                header_line[: status_match.start()]
                + status_match.group(1)
                + status
                + header_line[status_match.end() :]
            )
            lines[index] = header_line
            for receipt_line, refreshed in _close_receipt_updates(
                text, args.id, header_line, args.ledger
            ).items():
                lines[receipt_line] = refreshed

        effect = note.splitlines()
        end = _find_entry_span(lines, _fence_mask(lines), index)
        block = list(effect)
        if _needs_blank_before_block(lines, end, block):
            block.insert(0, "")
        lines[end:end] = block
        candidate = _with_final_newline(text, lines)
        end += len(block)
        if header_mutation is not None:
            mutated = header_mutation(candidate)
            if len(mutated.splitlines()) != len(candidate.splitlines()):
                raise LedgerError("header mutation changed the entry's line count")
            candidate = mutated
            lines, index = _locate_finding_header(candidate, args.id)
            header_line = lines[index]
        lines[end:end] = [RECEIPT_PLACEHOLDER]
        candidate = _with_final_newline(candidate, lines)
        if _strict_reporting_enabled():
            candidate_findings, _problems, _vocabulary = parse(
                args.ledger, text=candidate
            )
            candidate_target = next(
                finding for finding in candidate_findings if finding.id == args.id
            )
            admission_issues = _impact_admission_issues(
                candidate_target, f"{args.id} (line {candidate_target.line})"
            )
            if admission_issues:
                raise LedgerError("\n".join(admission_issues))

        decisions = _args_decisions(args)
        location_prefix = re.compile(r"^.*?:\d+: ")

        def without_location(issue: str) -> str:
            return location_prefix.sub("", issue, count=1)

        def without_placeholder(source: str) -> str:
            # build inserts RECEIPT_PLACEHOLDER, which is not JSON; the real
            # receipt is written after this function returns.
            return _with_final_newline(
                source,
                [
                    line
                    for line in source.splitlines()
                    if line != RECEIPT_PLACEHOLDER
                ],
            )

        after_issues, before_issues = _candidate_citation_issues(
            ctx,
            decisions,
            *(
                LedgerSnapshot(args.ledger, without_placeholder(source))
                for source in (candidate, text)
            ),
        )
        remaining = [without_location(issue) for issue in before_issues]
        introduced: list[str] = []
        for issue in after_issues:
            stripped = without_location(issue)
            try:
                remaining.remove(stripped)
            except ValueError:
                introduced.append(stripped)
        if introduced:
            raise LedgerError(
                f"{command} {args.id} refused: " + "\n".join(introduced)
            )

        receipt_postcondition = _receipt_postcondition(
            command=command,
            operation=request.operation,
            results=[args.id],
            decisions=False,
        )
        if header_line is not None:
            status_postcondition = _finding_header_postcondition(
                args.id,
                {field.lower(): value for field, value in header_changes.items()}
                if header_changes is not None else {"status": status},
            )

            def close_postcondition(
                findings: LedgerSnapshot, decisions: LedgerSnapshot | None
            ) -> bool:
                return status_postcondition(
                    findings, decisions
                ) and receipt_postcondition(findings, decisions)

            postcondition = close_postcondition
        else:
            postcondition = receipt_postcondition
        _register_ledger_commit(
            ctx,
            f"docs(findings): {command} {args.id}",
            [args.id],
            postcondition,
        )
        if header_line is None:
            return candidate, [args.id], effect
        return (
            candidate,
            [args.id],
            effect,
            {
                "header_sha256": _sha256_text(header_line),
                "header_status": HEADER_RE.match(header_line).group("status"),
            },
        )

    _locked_receipted_mutation(ctx, args.ledger, request, build)
    if command == "close":
        append_drain_breadcrumb(f"step 10 finding closed {args.id}", "handled")
        print(
            f"closed {args.id} with note from {note_path}"
            f"{_written_ledger_suffix(args.ledger)}"
        )
    elif command == "set-header":
        if args.status in {"handled", "rejected"}:
            append_drain_breadcrumb(f"step 10 finding closed {args.id}", args.status)
        print(
            f"updated header for {args.id} with note from {note_path}"
            f"{_written_ledger_suffix(args.ledger)}"
        )
    else:
        print(
            f"annotated {args.id} from {note_path}"
            f"{_written_ledger_suffix(args.ledger)}"
        )
    return 0


def cmd_annotate(ctx: CommandContext, args: argparse.Namespace) -> int:
    """Insert a file's lines into one finding entry under the ledger lock."""
    return _mutate_finding_note(
        ctx, args, command="annotate", note_path=args.file
    )


def cmd_close(ctx: CommandContext, args: argparse.Namespace) -> int:
    """Mark one finding handled and append its closing note under one receipt."""
    return _mutate_finding_note(
        ctx, args, command="close", note_path=args.note_file, status="handled"
    )


def _append_decision_entry(ledger_text: str, entry: str, section: str | None) -> str:
    """Append decision text, reusing a matching tail section when requested."""
    base = ledger_text.rstrip()
    label = (
        section
        or f"{datetime.now().astimezone():%Y-%m-%d} — recorded through the decisions lock"
    )
    lines, _matches = _decision_heading_matches(base, include_pending=True)
    mask = _fence_mask(lines)
    last_section = next(
        (
            line
            for index, line in reversed(list(enumerate(lines)))
            if mask[index] is FenceState.OUTSIDE and line.startswith("## ")
        ),
        None,
    )
    if last_section == f"## {label}":
        return base + "\n\n" + entry.strip() + "\n"
    return base + "\n\n" + f"## {label}" + "\n\n" + entry.strip() + "\n"


SECTION_LINE_SEPARATOR_RE = re.compile(r"[\n\r\v\f\x1c-\x1e\x85\u2028\u2029]")


def _check_decision_section(section: str | None) -> None:
    """Reject section labels that could inject another ledger line."""
    if section is not None and SECTION_LINE_SEPARATOR_RE.search(section) is not None:
        raise LedgerError(
            "--section must be a single-line label without control line separators"
        )


def cmd_record_decision(ctx: CommandContext, args: argparse.Namespace) -> int:
    """Append pending decisions through the decisions ledger's writer lock."""
    _check_decision_section(args.section)
    raw_entry, entry = _read_mutation_input(args.file)
    input_metadata, input_meta_issues = LedgerSnapshot(args.file, entry).metadata_scan
    if input_meta_issues:
        raise LedgerError("invalid ledger metadata in decision input:\n" + "\n".join(input_meta_issues))
    if any(
        meta.data.get("kind") == MUTATION_RECEIPT_KIND
        for meta in input_metadata
    ):
        raise LedgerError(
            f"{args.file} contains reserved mutation-receipt metadata; "
            "mutation inputs cannot supply replay evidence"
        )
    _lines, pending = _decision_heading_matches(entry, include_pending=True)
    if not any(match.group("id") == PENDING_DECISION_ID for _, match in pending):
        raise LedgerError(
            f"{args.file} must contain at least one ### {PENDING_DECISION_ID} heading"
        )
    clause_one_issues = _decision_clause_one_issues(entry)
    if clause_one_issues:
        raise LedgerError(
            f"{args.file} decision entries must include tasks/decisions.md clause 1 "
            "fields (Question, Chosen, Rejected, Reason):"
            + chr(10)
            + chr(10).join(clause_one_issues)
        )
    request = _mutation_request(
        "record-decision",
        "decisions-ledger",
        raw_entry,
        args.section,
        getattr(args, "request_id", None),
    )
    date = f"{datetime.now().astimezone():%Y%m%d}"

    def build(text: str) -> tuple[str, list[str], list[str]]:
        taken = {
            match.group("id")
            for _index, match in _decision_heading_matches(text)[1]
        }
        taken.update(_clone_allocation_ids(allocation_root, args.decisions))
        rewritten, minted = _allocate_pending(
            entry,
            "d",
            date,
            taken,
            PENDING_DECISION_ID,
            lambda value: _decision_heading_locations(value, include_pending=True),
        )
        if PENDING_DECISION_ID in rewritten:
            raise LedgerError(f"{PENDING_DECISION_ID} survived decision id allocation")
        effect = rewritten.strip().splitlines()
        candidate = _append_decision_entry(text, rewritten, args.section)
        _resolved, citation_issues = _citation_resolution(
            _read_snapshot(ctx, args.ledger), LedgerSnapshot(args.decisions, candidate)
        )
        if citation_issues:
            raise LedgerError("\nFAIL ".join(citation_issues))
        candidate = candidate.rstrip() + "\n" + RECEIPT_PLACEHOLDER + "\n"
        _register_ledger_commit(
            ctx,
            f"docs(decisions): record {' '.join(minted)}",
            minted,
            _receipt_postcondition(
                command="record-decision",
                operation=request.operation,
                results=minted,
                decisions=True,
            ),
        )
        return candidate, minted, effect

    with _id_allocation_fence(ctx, args.decisions) as allocation_root:
        allocated = _locked_receipted_mutation(ctx, args.decisions, request, build)
    print(
        f"recorded decision(s) as {' '.join(allocated)}"
        f"{_written_ledger_suffix(args.decisions)}"
    )
    return 0


def cmd_set_trailer(ctx: CommandContext, args: argparse.Namespace) -> int:
    """Set supersession references and refresh covering receipts atomically.

    An entry that predates the trailer requirement has the bullet ADDED rather
    than being refused; see the insertion branch for why it is added bare.
    """
    args.ledger = _canonical_ledger_path(args.ledger)
    args.decisions = _canonical_ledger_path(args.decisions)
    # `-` alone is the documented unsuperseded state, so a mistaken supersession
    # can be reverted through the same receipted write that made it.
    clearing = args.superseded_by in (["-"], ["`-`"])
    references = [] if clearing else args.superseded_by
    if any(re.fullmatch(DECISION_REFERENCE_PATTERN, ref) is None for ref in references):
        raise LedgerError("--superseded-by requires decision references, or `-` alone to clear")
    written = ", ".join(references) or "-"
    identities = [ref.removeprefix("local:") for ref in references]
    if len(set(identities)) != len(identities):
        raise LedgerError("--superseded-by contains duplicate references")
    with _ledger_mutation_scope(ctx, args.decisions) as original:
        metadata = _validated_mutation_metadata(original, args.decisions)
        lines, headings = _decision_heading_matches(original)
        targets = [index for index, match in headings if match.group("id") == args.id]
        if len(targets) != 1:
            raise LedgerError(f"expected exactly one decision {args.id}; found {len(targets)}")
        known = {match.group("id") for _, match in headings}
        for ref in references:
            owner, separator, identifier = ref.rpartition(":")
            if not separator or owner == "local":
                if identifier == args.id:
                    raise LedgerError("a decision cannot supersede itself")
                if identifier not in known:
                    raise LedgerError(f"replacement decision {ref} does not exist locally")
        mask = _fence_mask(lines)
        start = targets[0]
        end = min(
            _find_entry_span(lines, mask, start),
            next((index for index, _ in headings if index > start), len(lines)),
        )
        # Identity for the replace path: nothing is inserted, so `shifted` below
        # never moves an index. Set here rather than in the branch so the closure
        # cannot read an unbound name when no insertion happens.
        inserted_at, inserted_count = len(lines), 0
        trailers = []
        for index in range(start + 1, end):
            if mask[index] is not FenceState.OUTSIDE:
                continue
            masked_line = _mask_inline_code_spans(lines[index])
            for marker in SUPERSEDED_BY_MARKER_RE.finditer(masked_line):
                trailers.append((index, SUPERSEDED_BY_RE.match(masked_line, marker.start())))
        if not trailers:
            # The trailer became a requirement partway through the ledger's life,
            # so the entries written before it were unreachable by the one command
            # allowed to route a superseded decision forward — and hand-editing is
            # barred, because it takes no lock while `merge-inbox` may hold one.
            # Measured in Korrigio 2026-09-21: 598 of 707 entries, back to
            # `d-20260816-01`. Appending the bullet is inside what this command
            # already does; it holds the ledger lock and has validated both ids.
            #
            # A bare `**Superseded-by:**` bullet, not the canonical
            # `**Decided by:** … · **Superseded-by:** …` pair: who decided an entry
            # that never recorded it is not recoverable here, and inventing a
            # decider would write a false attribution into the very ledger whose
            # attributions the rules exist to protect. `load_decisions` reads the
            # trailer per line, so a standalone bullet supersedes exactly as the
            # paired form does.
            #
            # The bullet goes BEFORE the entry's trailing receipt line, not after
            # it: a `record-decision` receipt is the last line of the batch it
            # covers, and a bullet appended past it would read as belonging to
            # nothing. That puts the insertion inside a covering effect window,
            # which the loop below repairs — see `shifted`.
            insertion = end
            while insertion > start + 1 and (
                not lines[insertion - 1].strip()
                or lines[insertion - 1].startswith(LEDGER_META_PREFIX)
            ):
                insertion -= 1
            addition = [f"* **Superseded-by:** {written}"]
            if _needs_blank_before_block(lines, insertion, addition):
                addition.insert(0, "")
            lines[insertion:insertion] = addition
            inserted_at, inserted_count = insertion, len(addition)
            changed = set(range(insertion, insertion + inserted_count))
        elif len(trailers) != 1 or trailers[0][1] is None:
            raise LedgerError(f"decision {args.id} requires exactly one valid Superseded-by trailer")
        else:
            index, match = trailers[0]
            assert match is not None
            lines[index] = (
                lines[index][:match.start("refs")]
                + written
                + lines[index][match.end("refs"):]
            )
            changed = {index}
        # A record-decision receipt can cover a whole batch. Refresh its entire
        # effect, keeping operation/input identity so the original append replays.
        # Process in file order in case a covering effect contains earlier metadata.
        #
        # `metadata` was scanned from the ORIGINAL text, so every index it carries
        # has to be moved across the insertion before it means anything in `lines`.
        # A batch receipt sits after the last entry it covers, so adding a trailer
        # to any earlier entry of that batch lands inside the hashed effect and
        # widens it by exactly the inserted lines. Leaving `effect_lines` alone
        # would rehash a window sliding off the front of its own effect.
        def shifted(index: int) -> int:
            return index + inserted_count if index >= inserted_at else index

        _refresh_receipt_effects(lines, metadata, changed, shifted=shifted)
        candidate = "\n".join(lines) + ("\n" if original.endswith("\n") else "")
        candidate_ledger = LedgerSnapshot(args.decisions, candidate)
        issues = _validate_snapshot(candidate_ledger)
        _resolved, citation_issues = _citation_resolution(
            _read_snapshot(ctx, args.ledger), candidate_ledger
        )
        issues += citation_issues
        if issues:
            raise LedgerError("the mutation would leave the ledger invalid:\n" + "\n".join(issues))
        if candidate == original:
            _fsync_directory(args.decisions.parent)
        else:
            _register_ledger_commit(
                ctx,
                f"docs(decisions): set trailer for {args.id}",
                [args.id, *references],
                _decision_trailer_postcondition(args.id, references),
            )
            _write_if_unchanged(ctx, args.decisions, original, candidate, durable_directory=True)
    print(
        f"set {args.id} Superseded-by: {written}"
        f"{_written_ledger_suffix(args.decisions)}"
    )
    return 0


# ==== src/findings/renumber.py: Re-allocate colliding unpublished ids before a replay.

RENUMBER_RECONCILIATION_NAME = "findings-renumber-pending.json"


class RenumberCheckoutInconsistent(LedgerError):
    """The ref moved but neither checkout update nor restoration completed."""


@dataclass(frozen=True)
class RenumberUnpublishedResult:
    old_tip: str
    new_tip: str
    mapping: dict[str, str]


def _renumber_ref(root: Path) -> str:
    result = _git_for_ledger(root, "symbolic-ref", "-q", "HEAD")
    if result.returncode == 0:
        return result.stdout.strip()
    if result.returncode == 1:
        return "HEAD"
    raise LedgerError(f"could not identify HEAD: {_git_failure_detail(result)}")


def _renumber_pending_path(root: Path) -> Path:
    directory = _allocation_git(root, "rev-parse", "--path-format=absolute", "--git-dir")
    return Path(directory.stdout.strip()) / RENUMBER_RECONCILIATION_NAME


@dataclass
class RenumberReceiptReconciliation:
    """Publish-lock-owned receipt transaction, valid only inside its scope."""

    root: Path
    inbox: Path
    pending: Path
    active: bool = True

    def _require_active(self) -> None:
        if not self.active:
            raise LedgerError("renumber receipt scope is no longer held")

    def prepare(
        self, branch_ref: str, old_tip: str, final_tip: str, mapping: Mapping[str, str],
    ) -> None:
        """Record the caller's final tip before its CAS, without changing receipts."""
        self._require_active()
        if self.pending.exists():
            raise LedgerError(f"pending renumber reconciliation already exists: {self.pending}")
        if not mapping:
            return
        if branch_ref != "HEAD" and not branch_ref.startswith("refs/heads/"):
            raise LedgerError(f"invalid reconciliation branch ref {branch_ref!r}")
        for tip in (old_tip, final_tip):
            if _allocation_git(self.root, "rev-parse", "--verify", f"{tip}^{{commit}}").stdout.strip() != tip:
                raise LedgerError(f"reconciliation requires a resolved commit: {tip}")
        for old, new in mapping.items():
            if (ENTRY_ID_RE.fullmatch(old) is None
                    or ENTRY_ID_RE.fullmatch(new) is None
                    or old[:11] != new[:11] or old == new):
                raise LedgerError("invalid renumber reconciliation mapping")
        self._receipts()  # Refuse unreadable receipts before the ref can move.
        record = {
            "v": 1, "receipt_directory": str(receipt_directory(self.inbox)),
            "branch_ref": branch_ref, "old_tip": old_tip, "final_tip": final_tip,
            "mapping": dict(mapping),
        }
        _atomic_write(self.pending, json.dumps(record, sort_keys=True) + "\n", durable_directory=True)

    def _receipts(self) -> list[tuple[Path, dict[str, str]]]:
        directory = receipt_directory(self.inbox)
        try:
            paths = sorted(directory.iterdir())
        except FileNotFoundError:
            return []
        receipts = []
        for path in paths:
            if path.suffix == ".json":
                record = _read_receipt(path)
                if record is not None:
                    receipts.append((path, record))
        return receipts

    def discard(self) -> None:
        """Discard a record after a caller's failed CAS, leaving receipts intact."""
        self._require_active()
        self.pending.unlink(missing_ok=True)
        _fsync_directory(self.pending.parent)

    def complete(self) -> None:
        """Settle an interrupted or completed CAS while exclusively owning its lock."""
        self._require_active()
        try:
            raw = self.pending.read_text(encoding="utf-8")
        except FileNotFoundError:
            return
        try:
            data = json.loads(raw, object_pairs_hook=_metadata_object)
        except (*_JSON_ERRORS, DuplicateLedgerMetadataKey) as exc:
            raise LedgerError(f"invalid renumber reconciliation {self.pending}: {exc}") from exc
        if (
            not isinstance(data, dict)
            or set(data) != {"v", "receipt_directory", "branch_ref", "old_tip", "final_tip", "mapping"}
            or data["v"] != 1
            or data["receipt_directory"] != str(receipt_directory(self.inbox))
            or not isinstance(data["branch_ref"], str)
            or (data["branch_ref"] != "HEAD" and not data["branch_ref"].startswith("refs/heads/"))
            or not all(isinstance(data[key], str) and re.fullmatch(r"[0-9a-f]{40,64}", data[key])
                       for key in ("old_tip", "final_tip"))
            or not isinstance(data["mapping"], dict)
            or not all(isinstance(old, str) and isinstance(new, str)
                       and ENTRY_ID_RE.fullmatch(old)
                       and ENTRY_ID_RE.fullmatch(new)
                       and old[:11] == new[:11] and old != new
                       for old, new in data["mapping"].items())
        ):
            raise LedgerError(f"invalid renumber reconciliation {self.pending}")
        current = _allocation_git(self.root, "rev-parse", "--verify", data["branch_ref"]).stdout.strip()
        texts = _renumber_ledgers(self.root, current)
        entries = set().union(*(_renumber_entries(texts[path], kind)
                                for path, kind in MERGE_DRIVER_LEDGERS.items()))
        # A later rebase can replace final_tip while preserving the rewrite.
        # Published entries may still use the old ids, so check the new entries.
        if set(data["mapping"].values()) <= entries:
            for path, receipt in self._receipts():
                identifier = receipt.get("id")
                if identifier in data["mapping"]:
                    receipt["id"] = data["mapping"][identifier]
                    _write_receipt(path, receipt)
            if receipt_directory(self.inbox).exists():
                _fsync_directory(receipt_directory(self.inbox))
            self.discard()
        else:
            contains_final = _git_for_ledger(self.root, "merge-base", "--is-ancestor", data["final_tip"], current)
            contains_old = _git_for_ledger(self.root, "merge-base", "--is-ancestor", data["old_tip"], current)
            if contains_old.returncode == 0 and contains_final.returncode == 1:
                self.discard()
                return
            raise LedgerError(
                f"cannot settle renumber reconciliation {self.pending}: "
                f"{data['branch_ref']} holds {current} without every rewritten entry "
                f"and is not an unapplied descendant of {data['old_tip']}"
            )


@contextmanager
def renumber_receipt_scope(root: Path) -> Iterator[RenumberReceiptReconciliation]:
    """Settle, prepare and finish a checkout's record under its inbox publish lock.

    The drain calls prepare after rebasing, holds this scope through its branch
    CAS, then calls complete on success or discard on a failed CAS. A failed
    receipt rewrite keeps the record for the next operation or file retry.
    """
    root = root.resolve()
    inbox = root / "tasks/findings-inbox"
    with _publish_lock(publish_lock_path(inbox)):
        transaction = RenumberReceiptReconciliation(root, inbox, _renumber_pending_path(root))
        try:
            transaction.complete()
            yield transaction
        finally:
            transaction.active = False


def _renumber_ledger_blobs(root: Path, commit: str) -> dict[str, str | None]:
    """Name each ledger's blob at ``commit`` without reading its content."""
    blobs: dict[str, str | None] = {}
    for relative in MERGE_DRIVER_LEDGERS:
        entry = _head_file_blob_entry(root, commit, relative, strict=True)
        if entry is not None and entry[0] not in {"100644", "100755"}:
            raise LedgerError(f"cannot rewrite non-regular ledger {commit}:{relative}")
        blobs[relative] = None if entry is None else entry[1]
    return blobs


def _renumber_ledgers(root: Path, commit: str) -> dict[str, str]:
    return {relative: _renumber_blob_text(root, blob)
            for relative, blob in _renumber_ledger_blobs(root, commit).items()}


def _renumber_blob_text(root: Path, blob: str | None) -> str:
    if blob is None:
        return ""
    result = _git_for_ledger_bytes(root, "cat-file", "blob", blob)
    if result.returncode:
        raise LedgerError(f"could not read ledger blob {blob}")
    return result.stdout.decode("utf-8")


def _renumber_entries(text: str, kind: str) -> dict[str, str]:
    ledger = LedgerSnapshot(Path(f"{kind}.md"), text)
    lines, mask = ledger.lines, ledger.fence_states
    if kind == "findings":
        _lines, matches, _orphans = _unfenced_header_matches(text, mask)
        headings = [(heading, match) for heading, _header, match in matches]
    else:
        _lines, headings = _decision_heading_matches(text, mask)
    metadata, issues = ledger.metadata_scan
    if issues:
        raise LedgerError("invalid ledger metadata: " + "\n".join(issues))
    receipts = {meta.line - 1 for meta in metadata if meta.data.get("kind") == MUTATION_RECEIPT_KIND}
    return {
        match.group("id"): "\n".join(
            lines[index] for index in range(start, _find_entry_span(lines, mask, start))
            if index not in receipts
        ).strip()
        for start, match in headings
    }


def _renumber_introductions(
    root: Path, commits: list[str], base_ids: set[str],
    blobs: dict[str, dict[str, str | None]], texts: dict[str, str] | None = None,
) -> dict[str, str]:
    """Record each id's first introduced form, parsing every distinct ledger blob once.

    A full ledger is tens of MB as a Python string, and a range can hold hundreds
    of commits that never touch a ledger, so texts are kept only when the caller
    passes ``texts`` (the local range it will rewrite), keyed by blob id.
    """
    introduced: dict[str, str] = {}
    parsed: set[tuple[str, str]] = set()
    for commit in commits:
        blobs[commit] = _renumber_ledger_blobs(root, commit)
        for relative, kind in MERGE_DRIVER_LEDGERS.items():
            blob = blobs[commit][relative]
            if blob is None or (relative, blob) in parsed:
                continue
            parsed.add((relative, blob))
            text = _renumber_blob_text(root, blob)
            if texts is not None:
                texts[blob] = text
            for identifier, form in _renumber_entries(text, kind).items():
                if identifier not in base_ids:
                    introduced.setdefault(identifier, form)
    return introduced


def _renumber_local_line(
    line: str, mapping: Mapping[str, str], *,
    contexts: Mapping[str, LedgerMeta] | None = None,
) -> str:
    """Use the resolver's qualifier grammar and occurrence ownership."""
    for pattern in (QUALIFIED_FINDING_RE, QUALIFIED_DECISION_RE):
        def replace_id(match: re.Match[str]) -> str:
            identifier = match.group("id")
            if (match.group("owner") not in {None, "local"}
                    or (match.group("owner") is None and contexts and identifier in contexts)):
                return match.group(0)
            return match.group(0)[:match.start("id") - match.start()] + mapping.get(identifier, identifier)
        line = pattern.sub(replace_id, line)
    return line


def _renumber_lines_text(original: str, lines: list[str]) -> str:
    """Retain each line's exact ending when replacing its contents."""
    return "".join(
        new + raw[len(old):]
        for raw, old, new in zip(original.splitlines(keepends=True), original.splitlines(), lines, strict=True)
    )


def _renumber_ledger_texts(texts: dict[str, str], mapping: Mapping[str, str]) -> dict[str, str]:
    paths = {"findings": "tasks/findings.md", "decisions": "tasks/decisions.md"}
    metadata = {}
    occurrences = {}
    fence_states = {}
    lines = {}
    for kind, relative in paths.items():
        ledger = LedgerSnapshot(Path(relative), texts[relative])
        issues = _metadata_issues(ledger)
        if issues:
            raise LedgerError("cannot refresh invalid receipts: " + "\n".join(issues))
        metadata[kind] = ledger.metadata_scan[0]
        occurrences[kind], _issues = _citation_occurrences(ledger, kind, all_ids=True)
        fence_states[kind] = ledger.fence_states
        lines[kind] = list(ledger.lines)
    contexts = {_citation_context_key(meta.data): meta for meta in metadata["decisions"]
                if meta.data.get("kind") == CITATION_CONTEXT_KIND}
    for kind in paths:
        protected: dict[int, dict[str, LedgerMeta]] = {}
        for occurrence in occurrences[kind]:
            context = _occurrence_context(occurrence, contexts)
            if context is not None:
                protected.setdefault(occurrence.line - 1, {})[occurrence.cited_id] = context
        meta_lines = {meta.line - 1 for meta in metadata[kind]}
        for index, line in enumerate(lines[kind]):
            if index not in meta_lines and fence_states[kind][index] is FenceState.OUTSIDE:
                lines[kind][index] = _renumber_local_line(line, mapping, contexts=protected.get(index))
    # Metadata lines are not citation occurrences, so one scan per source after
    # the line rewrites above serves every context below.
    rewritten_occurrences = {
        kind: _citation_occurrences(
            LedgerSnapshot(Path(relative), "\n".join(lines[kind])), kind, all_ids=True
        )[0]
        for kind, relative in paths.items()
    }
    for meta in metadata["decisions"]:
        if meta.data.get("kind") != CITATION_CONTEXT_KIND:
            continue
        data = dict(meta.data)
        key = _citation_context_key(data)
        source = str(data["source"])
        matched = next((occ for occ in occurrences[source]
                        if _occurrence_context_key(occ) == key and occ.owner is None), None)
        if matched is None:
            raise LedgerError("cannot refresh unmatched citation-context declaration")
        data["entry"] = mapping.get(str(data["entry"]), data["entry"])
        data["line_sha256"] = _sha256_text(lines[source][matched.line - 1])
        if "corrections" in data:
            data["corrections"] = [mapping.get(value, value) for value in cast(list[str], data["corrections"])]
        # The changed line can now equal a preceding line. Recompute its ordinal
        # with the same occurrence scanner used by check.
        new_occurrence = next(occ for occ in rewritten_occurrences[source]
                              if occ.line == matched.line and occ.cited_id == matched.cited_id
                              and occ.owner is None)
        data["occurrence"] = new_occurrence.occurrence
        # Leave an untouched declaration byte-identical: re-serialising it would
        # rewrite published history (f-20261118-02).
        if data != meta.data:
            lines["decisions"][meta.line - 1] = _metadata_line(data)
    rewritten = {}
    for kind, relative in paths.items():
        original_lines = texts[relative].splitlines()
        # Only real (unfenced, heading-consumed) headers: a fenced quotation of a
        # header must not stand in for the entry's own header.
        headers = {match.group("id"): original_lines[header]
                   for _heading, header, match in _unfenced_header_matches(texts[relative], fence_states[kind])[1]}
        for meta in metadata[kind]:
            if meta.data.get("kind") != MUTATION_RECEIPT_KIND:
                continue
            data = dict(meta.data)
            data["target"] = mapping.get(str(data["target"]), data["target"])
            data["results"] = [mapping.get(value, value) for value in cast(list[str], data["results"])]
            header_changed = False
            if data["command"] in {"close", "set-header"}:
                original_header = headers.get(str(meta.data["target"]))
                if original_header is None:
                    raise LedgerError(f"cannot refresh receipt for missing header {meta.data['target']}")
                new_header = _renumber_local_line(original_header, mapping)
                header_changed = new_header != original_header
            if data == meta.data and not header_changed:
                # Untouched receipt: keep its bytes. A covered effect line that
                # changed is refreshed by _refresh_receipt_effects below.
                continue
            data["operation"] = _mutation_operation(data)
            if header_changed:
                # Reuse the locked header writer's coupling refresh.
                data = _receipt_with_header(data, new_header)
            lines[kind][meta.line - 1] = _metadata_line(data)
        changed = {index for index, (old, new) in enumerate(zip(original_lines, lines[kind], strict=True)) if old != new}
        _refresh_receipt_effects(lines[kind], metadata[kind], changed)
        rewritten[relative] = _renumber_lines_text(texts[relative], lines[kind])
    return rewritten


def _renumber_validate(texts: dict[str, str], root: Path) -> None:
    ledger, decisions = (
        LedgerSnapshot(root / relative, texts[relative])
        for relative in ("tasks/findings.md", "tasks/decisions.md")
    )
    valid, detail = _validate_pair(root, ledger, decisions, ledger.path.parent / BUILD_LEDGER_NAME)
    if not valid:
        raise LedgerError("rewritten ledgers do not validate:\n" + detail)


def _renumber_tree_has_ids(
    root: Path, commit: str, mapping: Mapping[str, str], paths: set[str] | None = None
) -> str | None:
    tree = _allocation_git(root, "ls-tree", "-r", "-z", commit).stdout
    pattern = re.compile(rb"(?<![A-Za-z0-9_-])(?:" + b"|".join(value.encode() for value in mapping) + rb")(?![A-Za-z0-9_-])")
    for record in tree.split("\0"):
        if not record:
            continue
        fields, path = record.split("\t", 1)
        if paths is not None and path not in paths:
            continue
        _mode, kind, blob = fields.split()
        if kind != "blob":
            continue
        if any(part.startswith(".env") for part in Path(path).parts):
            continue
        content = _git_for_ledger_bytes(root, "cat-file", "blob", blob)
        if content.returncode:
            raise LedgerError(f"could not inspect {commit}:{path}")
        if pattern.search(content.stdout):
            return path
    return None


def _renumber_object(root: Path, kind: str, content: bytes) -> str:
    result = _git_for_ledger_env(root, dict(os.environ), "hash-object", "-w", "-t", kind, "--stdin", stdin=content)
    if result.returncode:
        raise LedgerError(f"could not write rewritten {kind}: {result.stderr.decode('utf-8', errors='replace').strip()}")
    return result.stdout.decode("ascii").strip()


def _renumber_commit(
    root: Path, commit: str, parent: str, texts: dict[str, str], mapping: Mapping[str, str]
) -> str:
    with tempfile.TemporaryDirectory(prefix="findings-renumber-") as scratch:
        environment = {**os.environ, "GIT_INDEX_FILE": str(Path(scratch) / "index")}
        result = _git_for_ledger_env(root, environment, "read-tree", commit)
        if result.returncode:
            raise LedgerError(_git_failure_detail(result))
        for relative, text in texts.items():
            entry = _head_file_blob_entry(root, commit, relative, strict=True)
            if entry is None:
                continue
            blob = _renumber_object(root, "blob", text.encode("utf-8"))
            result = _git_for_ledger_env(root, environment, "update-index", "--cacheinfo", f"{entry[0]},{blob},{relative}")
            if result.returncode:
                raise LedgerError(_git_failure_detail(result))
        result = _git_for_ledger_env(root, environment, "write-tree")
        if result.returncode:
            raise LedgerError(_git_failure_detail(result))
        tree = result.stdout.strip()
    original_commit = _git_for_ledger_bytes(root, "cat-file", "commit", commit)
    if original_commit.returncode:
        raise LedgerError(f"could not read commit {commit}")
    raw = original_commit.stdout.decode("utf-8")
    headers, message = raw.split("\n\n", 1)
    rewritten_headers = []
    drop_continuation = False
    for line in headers.splitlines():
        if line.startswith(" "):
            if not drop_continuation:
                rewritten_headers.append(line)
            continue
        drop_continuation = line.startswith(("gpgsig ", "gpgsig-sha256 ", "mergetag "))
        if drop_continuation:
            continue
        if line.startswith("tree "):
            line = f"tree {tree}"
        elif line.startswith("parent "):
            line = f"parent {parent}"
        rewritten_headers.append(line)
    message = "\n".join(_renumber_local_line(line, mapping) for line in message.split("\n"))
    return _renumber_object(root, "commit", ("\n".join(rewritten_headers) + "\n\n" + message).encode("utf-8"))


def _renumber_expect_head(root: Path, branch_ref: str, old_tip: str) -> None:
    if (_renumber_ref(root) != branch_ref
            or _allocation_git(root, "rev-parse", "HEAD").stdout.strip() != old_tip):
        raise LedgerError("HEAD moved while the unpublished range was read")
    if _allocation_git(root, "status", "--porcelain", "--untracked-files=all").stdout:
        raise LedgerError("working tree became dirty while the unpublished range was read")


def _renumber_move_head(root: Path, branch_ref: str, old_tip: str, new_tip: str) -> None:
    _renumber_expect_head(root, branch_ref, old_tip)
    _allocation_git(root, "update-ref", branch_ref, new_tip, old_tip)
    try:
        _allocation_git(root, "read-tree", "--reset", "-u", new_tip)
    except (LedgerError, OSError) as exc:
        try:
            _allocation_git(root, "update-ref", branch_ref, old_tip, new_tip)
            _allocation_git(root, "read-tree", "--reset", "-u", old_tip)
        except (LedgerError, OSError) as restore:
            raise RenumberCheckoutInconsistent(
                f"INCONSISTENT: checkout update from {old_tip} to {new_tip} failed: {exc}. "
                f"Restoration failed: {restore}. Recover with git reset --hard {old_tip}"
            ) from restore
        raise LedgerError(f"checkout update failed, restored {old_tip}: {exc}") from exc


def renumber_unpublished(
    root: Path, onto: str, *, reconcile_receipts: bool = True,
) -> RenumberUnpublishedResult:
    """Rewrite a clean linear range, including on a private detached HEAD.

    Drain callers pass reconcile_receipts=False and later use
    renumber_receipt_scope on the shared checkout with their final rebased tip.
    Raises LedgerError on refusal. No refs move until all candidates validate.
    """
    root = root.resolve()
    # `root` need not be the checkout this process works in: the drain passes a private one.
    ctx = CommandContext(Workspace(root))
    with ExitStack() as scope:
        scope.enter_context(_id_allocation_fence(ctx, ctx.workspace.ledger))
        for relative in MERGE_DRIVER_LEDGERS:
            lock = ledger_lock_path(root / relative)
            if held_ledger_lock_fd(lock) is None:
                acquired, waited = acquire_ledger_lock(lock)
                if not acquired:
                    raise LedgerError(_ledger_lock_busy_message(lock, waited))
                scope.callback(release_ledger_lock, lock)
        receipts = scope.enter_context(renumber_receipt_scope(root))
        old_tip = _allocation_git(root, "rev-parse", "--verify", "HEAD^{commit}").stdout.strip()
        branch_ref = _renumber_ref(root)
        onto_tip = _allocation_git(root, "rev-parse", "--verify", f"{onto}^{{commit}}").stdout.strip()
        if _allocation_git(root, "status", "--porcelain", "--untracked-files=all").stdout:
            raise LedgerError("working tree is dirty")
        base = _allocation_git(root, "merge-base", old_tip, onto_tip).stdout.strip()
        commits = _allocation_git(root, "rev-list", "--reverse", "--topo-order", f"{base}..{old_tip}").stdout.splitlines()
        if _allocation_git(root, "rev-list", "--merges", f"{base}..{old_tip}").stdout:
            raise LedgerError("unpublished range contains a merge commit")
        upstream = _allocation_git(root, "rev-list", "--reverse", "--topo-order", f"{base}..{onto_tip}").stdout.splitlines()
        blobs: dict[str, dict[str, str | None]] = {base: _renumber_ledger_blobs(root, base)}
        base_ids = set().union(*(
            _ledger_content(_renumber_blob_text(root, blob), MERGE_DRIVER_LEDGERS[path], strict=False)[0]
            for path, blob in blobs[base].items()
        ))
        local_texts: dict[str, str] = {}
        local_forms = _renumber_introductions(root, commits, base_ids, blobs, local_texts)
        published_forms = _renumber_introductions(root, upstream, base_ids, blobs)
        colliding = sorted(identifier for identifier in local_forms.keys() & published_forms.keys()
                           if local_forms[identifier] != published_forms[identifier])
        if not colliding:
            return RenumberUnpublishedResult(old_tip, old_tip, {})
        taken = set(local_forms) | set(published_forms) | base_ids
        for relative in MERGE_DRIVER_LEDGERS:
            taken.update(_clone_allocation_ids(root, root / relative))
        mapping = {identifier: _next_high_water_id(identifier[0], identifier[2:10], taken)
                   for identifier in colliding}
        ambiguous = _renumber_tree_has_ids(root, base, mapping)
        if ambiguous is not None:
            raise LedgerError(f"colliding id occurs in merge-base tree: {ambiguous}")
        changed = set()
        parent = base
        for commit in commits:
            changed.update(_allocation_git(root, "diff-tree", "--no-commit-id", "--name-only", "-r", "-z", parent, commit).stdout.rstrip("\0").split("\0"))
            parent = commit
        changed.difference_update(MERGE_DRIVER_LEDGERS)
        for commit in [base, *commits]:
            cited_path = _renumber_tree_has_ids(root, commit, mapping, changed)
            if cited_path is not None:
                raise LedgerError(f"colliding id occurs in changed non-ledger path: {cited_path}")
        tip = base
        # Commits that share both ledger blobs share one rewrite; only changed
        # ledgers are written into the replayed tree.
        rewrites: dict[tuple[str | None, ...], dict[str, str]] = {}
        for commit in commits:
            key = tuple(blobs[commit][relative] for relative in MERGE_DRIVER_LEDGERS)
            if key not in rewrites:
                texts = {relative: local_texts[blob] if blob is not None else ""
                         for relative, blob in blobs[commit].items()}
                rewritten = _renumber_ledger_texts(texts, mapping)
                rewrites[key] = {relative: text for relative, text in rewritten.items()
                                 if text != texts[relative]}
                if rewrites[key]:
                    _renumber_validate(rewritten, root)
            tip = _renumber_commit(root, commit, tip, rewrites[key], mapping)
        _renumber_expect_head(root, branch_ref, old_tip)
        if reconcile_receipts:
            receipts.prepare(branch_ref, old_tip, tip, mapping)
        try:
            _renumber_move_head(root, branch_ref, old_tip, tip)
        except RenumberCheckoutInconsistent:
            # Our CAS succeeded. Keep its record for receipt recovery.
            raise
        except (LedgerError, OSError):
            # A failed CAS or a restored checkout published none of this
            # rewrite. Discard our record while still owning the publish lock,
            # including when another writer advanced the ref to a third tip.
            receipts.discard()
            raise
        if reconcile_receipts:
            receipts.complete()
        return RenumberUnpublishedResult(old_tip, tip, mapping)


def cmd_renumber_unpublished(ctx: CommandContext, args: argparse.Namespace) -> int:
    try:
        if ctx.explicit_allocation_paths:
            raise LedgerError("renumber-unpublished requires the default ledger paths")
        result = renumber_unpublished(ctx.workspace.root, args.onto)
    except RenumberCheckoutInconsistent as exc:
        print(str(exc), file=sys.stderr)
        return 1
    except (LedgerError, OSError, UnicodeError) as exc:
        print(f"REFUSING: {exc}", file=sys.stderr)
        return 1
    for old, new in result.mapping.items():
        print(f"renumbered {old} -> {new}")
    return 0


# ==== src/findings/filing.py: The file command and the state of one filing.

def _warn_filing_entry(
    ctx: CommandContext, entry: str, ledger: LedgerSnapshot, decisions: Path
) -> None:
    """Emit advisory filing context, blocking publication only on a ledger guard refusal."""
    try:
        findings, problems, vocabulary = parse(
            ledger.path, text=_entry_candidate_text(entry, ledger)
        )
        existing, _existing_problems, _existing_vocabulary = ledger.parsed
    except LedgerError as exc:
        print(f"WARN could not inspect filing context: {exc}", file=sys.stderr)
        return
    if len(findings) != 1 or problems or validate(
        findings, problems, vocabulary, allow_pending=True
    ):
        return

    finding = findings[0]
    if _impact_queue_enabled() and finding.impact_class(
        load_tooling_areas(ledger.lines, ledger.fence_states)
    )[0] == "unclassified":
        print(
            f"WARN {finding.id} has unclassified impact. Add '**Impact class:**' "
            f"with one of {sorted(IMPACT_CLASSES)}.",
            file=sys.stderr,
        )
    if finding.root != "-" and not any(
        other.root == finding.root for other in existing
    ):
        print(
            f"WARN Root slug '{finding.root}' has no other ledger entry; "
            "it will not form a cluster until another finding carries it.",
            file=sys.stderr,
        )
    body = _unfenced_body(finding)
    if finding.entry in {"inline", "lens"} and PROOF_BULLET_RE.search(body) is None:
        print(
            f"WARN {finding.id} is Entry: {finding.entry} and has no **Proof:** bullet.",
            file=sys.stderr,
        )
    if finding.entry == "build":
        try:
            with redirect_stdout(sys.stderr):
                _print_related_decisions(_related_decisions(ctx, [finding], decisions, ledger))
        except LedgerReadRefused:
            raise
        except (LedgerError, OSError, UnicodeError) as exc:
            print(
                f"WARN could not read related decisions for {finding.id}: {exc}",
                file=sys.stderr,
            )


def cmd_file_status(ctx: CommandContext, args: argparse.Namespace) -> int:
    """Read the content-derived filing receipt without taking any lock."""
    try:
        _refuse_controller_export_at(args.ledger, "file --status")
    except LedgerError as exc:
        print(f"FAIL {exc}", file=sys.stderr)
        return 1
    intake_sourced = args.entry.resolve().parent == intake_directory(args.inbox.resolve())
    if intake_sourced or args.entry == Path("-"):
        try:
            raw = (
                sys.stdin.buffer.read() if args.entry == Path("-")
                else args.entry.read_bytes()
            )
            text = _decode_entry_bytes(raw)
            if not intake_sourced:
                text = _stamp_filing_entry(text)
            entry, issues = _validate_entry_text(
                text, _read_snapshot_for_entry(ctx, args.ledger, args.entry), args.entry
            )
        except LedgerReadRefused:
            raise
        except (LedgerError, OSError, UnicodeError) as exc:
            entry, issues = None, [str(exc)]
    else:
        entry, issues = _read_and_validate_entry(ctx, args.entry, args.ledger)
    if issues:
        for issue in issues:
            print(f"FAIL {issue}", file=sys.stderr)
        return 1
    assert entry is not None
    receipt_path = _receipt_path(
        args.inbox, entry,
        filing_token=_intake_filing_token(args.entry) if intake_sourced else None,
    )
    receipt = _read_receipt(receipt_path)
    if receipt is None:
        print("none")
        return 0

    state = receipt["state"]
    if state == "publishing":
        published = args.inbox / receipt["published"]
        try:
            match = _published_filing_matches(published, entry)
        except LedgerError as exc:
            raise LedgerError(
                f"could not verify publishing receipt {receipt_path}: {exc}"
            ) from exc
        if match is None:
            print("none")
            return 0
        if match is False:
            raise LedgerError(
                f"publishing receipt {receipt_path} names {published}, "
                "but the linked inbox bytes do not match the entry digest"
            )
        print("published")
        return 0

    print(state)
    return 0


@dataclass(frozen=True)
class _StagedEntry:
    """One entry whose bytes the intake keeps until the filing is settled."""

    inbox: Path
    source: Path
    raw: bytes
    display_path: Path
    # Tells an --again filing apart from every other filing of the same text.
    token: str | None
    intake_sourced: bool

    @property
    def owned(self) -> bool:
        """This run minted the token, so a receipt under it can only be its own filing."""
        return self.token is not None and not self.intake_sourced


@dataclass(frozen=True)
class FileOutcome:
    """How far one filing came.

    With ``published`` the entry is in the inbox and waits for a merge. Without it the
    command ends with ``status``, and ``keeps_source`` says whether the intake copy is
    still the one to correct.
    """

    published: Path | None = None
    status: int = 0
    keeps_source: bool = False
    preconditions_checked: bool = False


def _stage_entry(ctx: CommandContext, args: argparse.Namespace) -> _StagedEntry | int:
    """Put the entry into the intake before anything can refuse it, or return an exit status."""
    inbox: Path = args.inbox.resolve()
    intake = intake_directory(inbox)
    source = args.entry.resolve()
    intake_sourced = args.entry != Path("-") and source.parent == intake
    display_path = source if intake_sourced else (
        Path("<stdin>") if args.entry == Path("-") else args.entry
    )
    replaces = getattr(args, "replaces", None)
    if replaces is not None:
        replaces = replaces.absolute()
        if (
            replaces.parent.resolve() != intake or replaces.is_symlink()
            or not replaces.is_file() or replaces.name.startswith(".")
            or replaces.suffix != ".md"
        ):
            print("FAIL --replaces must name a regular non-symlink, non-dot *.md file inside the intake", file=sys.stderr)
            return 2
        if intake_sourced:
            print("FAIL --replaces cannot be used with an intake entry path", file=sys.stderr)
            return 2
    if intake_sourced and bool(getattr(args, "again", False)):
        print("FAIL --again cannot be used with an intake path", file=sys.stderr)
        return 2
    token = _intake_filing_token(source) if intake_sourced else (
        _unique_suffix() if bool(getattr(args, "again", False)) else None
    )
    try:
        raw = sys.stdin.buffer.read() if args.entry == Path("-") else source.read_bytes()
        if not intake_sourced:
            try:
                text = _decode_entry_bytes(raw)
                stamped = _stamp_filing_entry(text)
                if stamped != text:
                    raw = stamped.encode("utf-8")
            except (UnicodeError, LedgerError):
                pass
            source = _stage_intake(inbox, raw, filing_token=token, replaces=replaces)
    except LedgerError as exc:
        print(f"FAIL {exc}", file=sys.stderr)
        temporary = getattr(exc, "staging_temporary", None)
        if temporary is not None:
            try:
                temporary.unlink(missing_ok=True)
            except OSError as cleanup_error:
                print(f"WARN could not remove staging temporary {temporary}: {cleanup_error}", file=sys.stderr)
        if isinstance(exc, PublishLockBusyError):
            if replaces is not None and not replaces.is_symlink() and replaces.is_file():
                _print_kept_intake(ctx, args, replaces, token)
            else:
                print(f"{replaces} is no longer in the intake; nothing was staged", file=sys.stderr)
            return 2
        return 1
    except (OSError, UnicodeError) as exc:
        print(f"FAIL could not stage entry: {exc}", file=sys.stderr)
        return 1
    return _StagedEntry(inbox, source, raw, display_path, token, intake_sourced)


def _receipt_covers(staged: _StagedEntry, entry: str, receipt: dict[str, str] | None) -> bool:
    """Whether the receipt's own copy of the entry makes the intake copy redundant."""
    return receipt is not None and (
        receipt["state"] in {"merged", "quarantined"}
        or (
            receipt["state"] == "published"
            and _intake_covered(staged.inbox, entry, staged.token)
        )
    )


def _settle_filing(
    staged: _StagedEntry, entry: str, receipt_path: Path, receipt: dict[str, str] | None,
    *, locked: bool,
) -> FileOutcome | None:
    """Return what the receipt already decides about this filing, or None to publish it.

    ``locked`` says the caller holds the publish lock. Only then can the intake copy be
    removed, and only then is a missing or superseded copy final.
    """
    source = staged.source
    # A fresh token proves ownership even when a sweep could not remove the source.
    own = (staged.owned or not source.exists()) and _receipt_covers(staged, entry, receipt)
    if not own and not source.exists():
        if locked:
            raise LedgerError(
                f"{source} was removed before this filing published it; nothing is kept"
            )
        return None
    if not own and locked:
        members = _intake_family_members(source)
        if members and _intake_name_order(members[-1]).order > _intake_name_order(source).order:
            print(
                f"FAIL {source} is superseded by {members[-1]}; correct or retry that file instead",
                file=sys.stderr,
            )
            return FileOutcome(status=1)
    if receipt is None or not (own or receipt["state"] in {"merged", "quarantined"}):
        return None
    published = staged.inbox / receipt["published"]
    filed_from_intake = staged.intake_sourced and receipt["state"] == "merged"
    if locked and source.exists() and (own or filed_from_intake):
        _complete_intake_filing(source, published)
    if receipt["state"] == "published":
        return FileOutcome(published=published)
    if receipt["state"] == "quarantined":
        print(
            f"FAIL this entry was quarantined: {receipt['reason']} at "
            f"{receipt['refused']}. Use --again to file it deliberately.",
            file=sys.stderr,
        )
        return FileOutcome(status=1, keeps_source=not own)
    if not own and not filed_from_intake:
        print(
            f"FAIL this entry was already filed as {receipt['id']} according to "
            f"{receipt_path}.",
            file=sys.stderr,
        )
        return FileOutcome(status=1)
    print(f"already filed as {receipt['id']}")
    return FileOutcome()


def _settle_before_publishing(
    staged: _StagedEntry, entry: str, receipt_path: Path, receipt: dict[str, str] | None
) -> FileOutcome | None:
    """Settle without the publish lock unless a redundant intake copy must be removed."""
    redundant = staged.source.exists() and receipt is not None and (
        _receipt_covers(staged, entry, receipt) if staged.owned
        else staged.intake_sourced and receipt["state"] == "merged"
    )
    if not redundant:
        return _settle_filing(staged, entry, receipt_path, receipt, locked=False)
    with ExitStack() as cleanup_lock:
        try:
            cleanup_lock.enter_context(_publish_lock(publish_lock_path(staged.inbox)))
        except LedgerError as exc:
            if not staged.owned:
                raise
            assert receipt is not None
            print(
                f"WARN published {staged.inbox / receipt['published']}; could not clean up "
                f"the retained intake copy {staged.source}: {exc} — the next merge clears it",
                file=sys.stderr,
            )
            return _settle_filing(staged, entry, receipt_path, receipt, locked=False)
        return _settle_filing(
            staged, entry, receipt_path, _read_receipt(receipt_path), locked=True
        )


def _publish_entry(
    ctx: CommandContext,
    args: argparse.Namespace,
    staged: _StagedEntry,
    entry: str,
    receipt_path: Path,
    ledger: LedgerSnapshot,
) -> FileOutcome:
    """Publish the staged entry once, or report the filing its receipt already settled."""
    try:
        receipt = _read_receipt(receipt_path)
    except LedgerError as exc:
        raise LedgerError(f"{exc}. Use --again to file deliberately.") from exc
    outcome = _settle_before_publishing(staged, entry, receipt_path, receipt)
    if outcome is not None:
        return outcome
    decisions = _args_decisions(args)
    citation_issues = _filing_citation_issues(ctx, entry, ledger, decisions)
    if citation_issues:
        raise LedgerError(
            f"{staged.display_path} does not validate with {decisions}: "
            + "; ".join(citation_issues)
        )
    preconditions_checked = False
    if not bool(getattr(args, "spool_only", False)):
        drain_held, _reason, _unreadable = _drain_lock_state(
            drain_lock_path(ctx, args.ledger)
        )
        if not drain_held:
            mode = _claim_finalisation_mode(
                ctx, args.ledger, merge_without_intent=ctx.intent is None
            )
            if mode == "deferred":
                _deferred_preconditions(ctx, args.ledger, decisions)
                preconditions_checked = True
    with _publish_lock(publish_lock_path(staged.inbox)):
        outcome = _settle_filing(
            staged, entry, receipt_path, _read_receipt(receipt_path), locked=True
        )
        if outcome is None:
            try:
                published = _publish_filing(staged.inbox, entry, filing_token=staged.token)
            except OSError as exc:
                raise LedgerError(f"could not publish filing to {staged.inbox}: {exc}") from exc
            _complete_intake_filing(staged.source, published)
            outcome = FileOutcome(published=published)
    return replace(outcome, preconditions_checked=preconditions_checked)


def _merge_published(
    ctx: CommandContext,
    args: argparse.Namespace, staged: _StagedEntry, published: Path, receipt_path: Path,
    *, preconditions_checked: bool,
) -> int:
    """Merge the published entry now, unless a drain owns the ledger and will do it."""
    drain_owns = f"drain owns the ledger and will merge this entry: {published}"
    lock_fd, lock, failure = _try_consumer_lock(ctx, args.ledger)
    if lock_fd is None and failure is None:
        print(drain_owns)
        return 0
    if failure is not None:
        print(
            f"WARNING consumer mutex {lock} unavailable "
            f"({_errno_name(failure.error)}: {failure.error}); falling back to diagnostic read"
        )
    # With the lock held, the marker describes the state this merge runs in. Without it,
    # this read is the only sign of a live drain.
    drain_held, reason, unreadable = _drain_lock_state(lock)
    if lock_fd is None and drain_held:
        print(drain_owns)
        return 0
    if reason is not None:
        # An unreadable lock and a leftover pid need different remedies, so only the
        # second one says STALE.
        warning = reason if unreadable else f"STALE drain lock {lock}: {reason}"
        print(f"WARNING {warning}; proceeding to merge")

    try:
        result = merge_inbox(
            ctx,
            staged.inbox,
            args.ledger,
            decisions=_args_decisions(args),
            preconditions_checked=preconditions_checked,
        )
    finally:
        if lock_fd is not None:
            ctx.consumer_lock_fd = lock_fd
            if not ctx.keep_consumer_lock:
                _release_consumer_lock(ctx)
    if result.returncode != 0:
        return result.returncode

    allocated = result.assigned_by_file.get(published, [])
    if allocated:
        print(f"filed finding as {allocated[0]}{_written_ledger_suffix(args.ledger)}")
        return 0
    try:
        merged_receipt = _read_receipt(receipt_path)
    except LedgerError as exc:
        print(
            f"WARNING filing completed, but could not read its final receipt "
            f"{receipt_path}: {exc}",
            file=sys.stderr,
        )
        return 0
    if merged_receipt is not None and merged_receipt["state"] == "quarantined":
        print(
            f"FAIL this entry was quarantined: {merged_receipt['reason']} at "
            f"{merged_receipt['refused']}.",
            file=sys.stderr,
        )
        return 1
    if merged_receipt is not None and merged_receipt["state"] == "merged":
        print(
            f"filed finding as {merged_receipt['id']}"
            f"{_written_ledger_suffix(args.ledger)} (concurrent merge)"
        )
    else:
        print(
            "entry was merged by a concurrent writer; the id could not be "
            "determined"
        )
    return 0


def cmd_file(ctx: CommandContext, args: argparse.Namespace) -> int:
    """Publish one pending finding, then merge it when no live drain owns the ledger."""
    try:
        _refuse_controller_export_at(args.ledger, "file")
    except LedgerError as exc:
        print(f"FAIL {exc}", file=sys.stderr)
        return 1
    staged = _stage_entry(ctx, args)
    if isinstance(staged, int):
        return staged

    outcome: FileOutcome | None = None
    try:
        # Intake is durable before any lock, as on every other filing path.
        # Settle before validation or the first terminal receipt read, including
        # retries that will return without publishing anything.
        if _renumber_pending_path(ctx.workspace.root).exists():
            with renumber_receipt_scope(ctx.workspace.root):
                pass
        ledger = _read_snapshot_for_entry(ctx, args.ledger, staged.display_path)
        entry, issues = _validate_entry_text(
            _decode_entry_bytes(staged.raw), ledger, staged.display_path
        )
        if issues:
            raise LedgerError("; ".join(issues))
        assert entry is not None
        _warn_filing_entry(ctx, entry, ledger, _args_decisions(args))
        receipt_path = _receipt_path(staged.inbox, entry, filing_token=staged.token)
        outcome = _publish_entry(ctx, args, staged, entry, receipt_path, ledger)
    except LedgerReadRefused:
        raise
    except (LedgerError, OSError, UnicodeError) as exc:
        print(f"FAIL {exc}", file=sys.stderr)
        return 2 if isinstance(exc, (PublishLockBusyError, LedgerDirtyError)) else 1
    finally:
        # Without an outcome the filing stopped early, and the intake copy is all there is.
        if (outcome is None or outcome.keeps_source) and staged.source.exists():
            _print_kept_intake(ctx, args, staged.source, staged.token)

    if outcome.published is None:
        return outcome.status
    if bool(getattr(args, "spool_only", False)):
        print(f"published finding entry: {outcome.published}; entry awaits a merge")
        return 0
    return _merge_published(
        ctx, args, staged, outcome.published, receipt_path,
        preconditions_checked=outcome.preconditions_checked,
    )


# ==== src/findings/cli.py: The argument parser, plan-only and vendored-copy refusals, and dispatch.

VENDORED_STAMP_PREFIX = "# agent-kit-sha256:"
VENDORED_STAMP_LINE_BYTES = 4096
GIT_ENTRY_NAME = ".git"

# Every CLI verb is classified once so plan-only mode cannot silently miss a
# newly added writer. ``file`` is guarded except for its read-only ``--status``
# form and its explicitly authorised planner spool form.
COMMAND_CLASSIFICATION = {
    "check": "read-only",
    "drain-status": "read-only",
    "inbox-filed-by": "read-only",
    "list": "read-only",
    "summary": "read-only",
    "next": "read-only",
    "unclaim": "guarded",
    "related": "read-only",
    "decisions": "read-only",
    "file": "guarded",
    "merge-inbox": "guarded",
    "finalize-claims": "guarded",
    "apply-answers": "guarded",
    "answer": "guarded",
    "commit-ledger": "guarded",
    "set-header": "guarded",
    "annotate": "guarded",
    "close": "guarded",
    "record-decision": "guarded",
    "set-trailer": "guarded",
    "merge-driver": "guarded",
    "renumber-unpublished": "guarded",
}

PLAN_INBOX_ENV = "DRAIN_PLAN_INBOX"


def _plan_only_file_exception(args: argparse.Namespace) -> bool:
    """Allow only the exact planner spool filing or read-only status form."""
    if args.command != "file":
        return False
    if bool(getattr(args, "status", False)):
        return True
    inbox = os.environ.get(PLAN_INBOX_ENV)
    return bool(
        getattr(args, "spool_only", False)
        and getattr(args, "inbox", None) is not None
        and inbox
        and args.inbox == Path(inbox)
    )


def _plan_only_refuses(args: argparse.Namespace) -> bool:
    """Refuse guarded verbs before any command-owned lock or write is touched."""
    if os.environ.get(PLAN_ONLY_ENV) != "1":
        return False
    claim_next = args.command == "next" and bool(getattr(args, "claim", False))
    if not _invocation_persists(args):
        return False
    if _plan_only_file_exception(args):
        return False
    print(
        f"REFUSING: {PLAN_ONLY_ENV}=1 forbids {args.command}" + (" --claim" if claim_next else ""),
        file=sys.stderr,
    )
    return True


def _invocation_persists(args: argparse.Namespace) -> bool:
    if args.command == "file" and bool(getattr(args, "status", False)):
        return False
    return COMMAND_CLASSIFICATION.get(args.command) == "guarded" or (
        args.command == "next" and bool(getattr(args, "claim", False))
    )


def _has_git_ancestor(directory: Path) -> bool:
    """Distinguish a directory outside Git from a failed repository probe."""
    return any(
        os.path.lexists(ancestor / GIT_ENTRY_NAME)
        for ancestor in (directory, *directory.parents)
    )


def _vendored_writer_refusal(ctx: CommandContext, args: argparse.Namespace) -> str | None:
    """A stamped vendored copy confines cwd-derived writes to its own repository.

    Explicit ledger paths express caller intent and remain exempt for consumer
    writer tests and deliberate cross-repository use. The unstamped kit copy
    serves any checkout. Copies outside a checkout are runtime snapshots and
    remain exempt. Failed probes inside a checkout refuse.
    """
    if not _invocation_persists(args) or args.command == "merge-driver":
        return None
    writes_decisions = args.command in {"record-decision", "set-trailer"}
    if ctx.explicit_ledger or (
        writes_decisions and ctx.explicit_decisions
    ):
        return None
    # Protected level-1 verbs retain their byte-identical supervisor contract.
    if not _impact_queue_enabled() and args.command in {"next", "check", "file", "merge-inbox"}:
        return None
    script = Path(os.path.abspath(__file__))
    try:
        with script.open("rb") as stream:
            first_line = stream.readline(VENDORED_STAMP_LINE_BYTES)
            stamped = first_line.endswith(b"\n") and stream.readline(
                VENDORED_STAMP_LINE_BYTES
            ).startswith(VENDORED_STAMP_PREFIX.encode())
    except OSError:
        return None
    if not stamped:
        return None
    if not _has_git_ancestor(script.parent):
        return None
    copy_refusal = (
        "REFUSING: cannot establish which repository the vendored findings.py "
        f"at {script} belongs to: "
    )
    copy_root, error = _probe_git_toplevel(cwd=script.parent)
    if copy_root is None:
        return copy_refusal + f"git rev-parse --show-toplevel: {error}"
    try:
        copy_common = _git_common_directory(
            script.parent, "git rev-parse --git-common-dir"
        )
    except LedgerError as exc:
        return copy_refusal + str(exc)
    target = args.decisions if writes_decisions else args.ledger
    try:
        cwd_common = _git_common_directory(
            ctx.workspace.root, "git rev-parse --git-common-dir"
        )
    except LedgerError as exc:
        return (
            f"REFUSING: cannot establish which repository the cwd-derived ledger "
            f"at {target} belongs to: {exc}"
        )
    if cwd_common != copy_common:
        return (
            f"REFUSING: {script} is the vendored findings.py of {copy_root}; "
            f"it writes only that repository's ledgers, not {target}. "
            "Run that repository's own scripts/findings.py, or the agent-kit copy."
        )
    return None


def build_parser() -> argparse.ArgumentParser:
    """The complete CLI; a test walks its subcommand table."""
    parser = argparse.ArgumentParser(
        description="Query and validate the findings ledger (tasks/findings.md)."
    )
    parser.add_argument("--ledger", type=Path, default=None, help=argparse.SUPPRESS)
    parser.add_argument("--decisions", type=Path, default=None, help=argparse.SUPPRESS)
    sub = parser.add_subparsers(dest="command", required=True)

    sub.add_parser(
        "check", help="validate every header and the decisions ledger's ids"
    ).set_defaults(func=cmd_check)
    p_renumber = sub.add_parser(
        "renumber-unpublished", help="re-allocate unpublished ids colliding with an upstream"
    )
    p_renumber.add_argument("--onto", required=True, help="published commit to replay onto")
    p_renumber.set_defaults(func=cmd_renumber_unpublished)
    sub.add_parser(
        "drain-status",
        help="exit 0 if this repo's consumer lock is held, 1 otherwise",
    ).set_defaults(func=cmd_drain_status)

    p_list = sub.add_parser("list", help="print findings")
    p_list.add_argument("--open", action="store_true", help="only status=open")
    p_list.add_argument("--area")
    p_list.add_argument("--root")
    p_list.add_argument(
        "--json",
        action="store_true",
        help="print a JSON array of findings on stdout; warnings stay on stderr",
    )
    p_list.add_argument(
        "--body",
        action="store_true",
        help="include unfenced body text in JSON",
    )
    p_list.add_argument(
        "--strict",
        action="store_true",
        help="exit 1 without output when validation finds a problem",
    )
    p_list.add_argument(
        "--raw",
        action="store_true",
        help="include exact source-byte entry digests and section headings in JSON",
    )
    p_list.set_defaults(func=cmd_list)

    p_summary = sub.add_parser(
        "summary", help="print counts, who is waiting, and what is drainable"
    )
    p_summary.add_argument(
        "--json",
        action="store_true",
        help="print the versioned summary object on stdout; warnings stay on stderr",
    )
    p_summary.add_argument("--inbox", type=Path, default=None, help=argparse.SUPPRESS)
    p_summary.set_defaults(func=cmd_summary)
    p_summary.add_argument("--exclude-tooling", action="store_true",
                           help="skip clusters whose open members all have tooling impact in drainable counts")

    p_next = sub.add_parser("next", help="print the highest-ranked pickable cluster")
    p_next.add_argument("--pin", help="force this finding's cluster")
    p_next.add_argument("--exclude-tooling", action="store_true",
                        help="skip clusters whose open members all have tooling impact unless explicitly pinned")
    p_next.add_argument("--automatic-pin", action="store_true", help=argparse.SUPPRESS)
    p_next.add_argument("--claim", action="store_true", help="atomically claim the selected findings for this session")
    p_next.add_argument(
        "--json",
        action="store_true",
        help="print a JSON object for the pick on stdout; warnings stay on stderr",
    )
    p_next.add_argument(
        "--exclude",
        action="append",
        default=[],
        metavar="root:<slug>|finding:<id>",
        help="exclude a cluster by its root slug or singleton finding id; repeatable",
    )
    p_next.add_argument(
        "--entry",
        choices=("build",),
        help="select the first remaining cluster at the effective build tier",
    )
    p_next.set_defaults(func=cmd_next)

    p_unclaim = sub.add_parser("unclaim", help="release this session's pick claims")
    p_unclaim.add_argument("ids", nargs="*", help="finding ids; omit to release all")
    p_unclaim.set_defaults(func=cmd_unclaim)

    p_rel = sub.add_parser("related", help="findings sharing an area or a file")
    p_rel.add_argument("--area")
    p_rel.add_argument("--file", action="append", help="repeatable")
    p_rel.add_argument("--inbox", type=Path, default=None, help=argparse.SUPPRESS)
    p_rel.set_defaults(func=cmd_related)

    p_file = sub.add_parser(
        "file", help="publish one pending finding entry through the inbox spool"
    )
    p_file.add_argument(
        "entry", type=Path, help="path to one complete ### finding entry, or - for stdin"
    )
    p_file.add_argument("--inbox", type=Path, default=None, help=argparse.SUPPRESS)
    p_file.add_argument("--replaces", type=Path, help="replace a kept intake entry after filing")
    p_file.add_argument(
        "--again",
        action="store_true",
        help="deliberately file byte-identical entry content again",
    )
    p_file.add_argument(
        "--spool-only",
        action="store_true",
        help="publish the entry without consulting the drain lock or merging",
    )
    p_file.add_argument(
        "--status",
        action="store_true",
        help="print the content-derived filing receipt state without writing",
    )
    p_file.set_defaults(func=cmd_file)

    p_merge = sub.add_parser("merge-inbox", help="fold the inbox into the ledger")
    p_merge.add_argument("--inbox", type=Path, default=None, help=argparse.SUPPRESS)
    p_merge.set_defaults(func=cmd_merge_inbox)

    p_filed = sub.add_parser("inbox-filed-by", help="list pending filings by session")
    p_filed.add_argument("--inbox", type=Path, default=None)
    p_filed.add_argument("--session", action="append", required=True)
    p_filed.set_defaults(func=cmd_inbox_filed_by)

    p_finalize = sub.add_parser(
        "finalize-claims", help="release prepared claims proven durable in HEAD"
    )
    p_finalize.add_argument("--inbox", type=Path, default=None, help=argparse.SUPPRESS)
    p_finalize.add_argument("--answers", type=Path, default=None, help=argparse.SUPPRESS)
    p_finalize.set_defaults(func=cmd_finalize_claims)

    p_dec = sub.add_parser(
        "decisions", help="print human-facing blockers waiting on a human"
    )
    p_dec.add_argument("ids", nargs="*", help="only these findings (default: all)")
    p_dec.set_defaults(func=cmd_decisions, answers=None)

    p_answers = sub.add_parser(
        "apply-answers", help="fold answered decisions in and unblock them"
    )
    p_answers.add_argument("--answers", type=Path, default=None, help=argparse.SUPPRESS)
    p_answers.add_argument("--hold-consumer-lock", action="store_true", help=argparse.SUPPRESS)
    p_answers.set_defaults(func=cmd_apply_answers)

    p_answer = sub.add_parser(
        "answer", help="publish one answer atomically through the answers spool"
    )
    p_answer.add_argument("id")
    p_answer.add_argument("--actor", required=True)
    p_answer.add_argument("--reason", default="")
    p_answer.add_argument("--decision")
    p_answer.add_argument("--answers", type=Path, default=None, help=argparse.SUPPRESS)
    p_answer.set_defaults(func=cmd_answer)

    p_commit = sub.add_parser(
        "commit-ledger", help=argparse.SUPPRESS
    )
    p_commit.add_argument("--expected", type=Path, required=True, help=argparse.SUPPRESS)
    p_commit.add_argument("--expected-head", required=True, help=argparse.SUPPRESS)
    p_commit.add_argument("--subject", default=None, help=argparse.SUPPRESS)
    p_commit.set_defaults(func=cmd_commit_ledger)

    p_header = sub.add_parser(
        "set-header", help="update selected finding header fields"
    )
    p_header.add_argument("id")
    p_header.add_argument("--status", choices=sorted(STATUSES))
    p_header.add_argument("--blocked")
    p_header.add_argument("--root")
    p_header.add_argument("--entry", choices=sorted(ENTRIES))
    p_header.add_argument("--note-file", type=Path, help="append a note in the same mutation")
    p_header.set_defaults(func=cmd_set_header)

    p_annotate = sub.add_parser("annotate", help="append file contents to a finding")
    p_annotate.add_argument("id")
    p_annotate.add_argument("file", type=Path)
    p_annotate.add_argument(
        "--request-id", help="stable caller identity for one intentional repeat"
    )
    p_annotate.set_defaults(func=cmd_annotate)

    p_close = sub.add_parser("close", help="mark a finding handled and append its note")
    p_close.add_argument("id")
    p_close.add_argument("--note-file", type=Path, required=True)
    p_close.add_argument(
        "--request-id", help="stable caller identity for one intentional repeat"
    )
    p_close.set_defaults(func=cmd_close)

    p_record = sub.add_parser(
        "record-decision", help="append decisions through the decisions ledger lock"
    )
    p_record.add_argument("file", type=Path)
    p_record.add_argument("--section")
    p_record.add_argument(
        "--request-id", help="stable caller identity for one intentional repeat"
    )
    p_record.set_defaults(func=cmd_record_decision)

    p_trailer = sub.add_parser(
        "set-trailer",
        help="set decision supersession references under the ledger lock, "
        "adding the trailer to an entry that has none",
    )
    p_trailer.add_argument("id")
    p_trailer.add_argument("--superseded-by", nargs="+", required=True)
    p_trailer.set_defaults(func=cmd_set_trailer)

    p_driver = sub.add_parser(
        "merge-driver",
        help="git merge driver for the append-only ledgers (%%O %%A %%B %%P)",
    )
    p_driver.add_argument("base", type=Path)
    p_driver.add_argument("ours", type=Path)
    p_driver.add_argument("theirs", type=Path)
    p_driver.add_argument("path")
    p_driver.add_argument(
        "--carry-upstream",
        help="frozen upstream SHA for receipt-backed worktree carry",
    )
    p_driver.set_defaults(func=cmd_merge_driver)

    return parser


def main(argv: list[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)
    root = _require_git_toplevel()
    if _plan_only_refuses(args):
        return 3
    workspace = Workspace(root)
    ctx = CommandContext(
        workspace,
        explicit_ledger=args.ledger is not None,
        explicit_decisions=args.decisions is not None,
        explicit_inbox=getattr(args, "inbox", None) is not None,
        # A filing keeps the shared consumer lock until the automatic exact-byte commit
        # attempt finishes in the outer ``finally`` block.
        keep_consumer_lock=args.command == "file",
    )
    if args.ledger is None:
        args.ledger = workspace.ledger
    try:
        args.ledger = _canonical_ledger_path(args.ledger)
        if args.decisions is None:
            # An explicit ledger pairs decisions, the default spools and the drain
            # lock with the checkout holding its canonical file, matching every
            # ledger lock and write target since f-20260915-09. A symlinked
            # tasks/findings.md belongs to the checkout holding the real file.
            # Mixing a fixture findings ledger with the real decisions ledger made
            # every cross-ledger citation check report the real ledger's ids as missing.
            args.decisions = args.ledger.parent / "decisions.md"
        args.decisions = _canonical_ledger_path(args.decisions)
    except (LedgerError, OSError, UnicodeDecodeError) as exc:
        print(f"FAIL {exc}", file=sys.stderr)
        return 1
    refusal = _vendored_writer_refusal(ctx, args)
    if refusal is not None:
        print(refusal, file=sys.stderr)
        return 3
    paired_spools = ctx.explicit_ledger and _impact_queue_enabled()
    if getattr(args, "inbox", None) is None and hasattr(args, "inbox"):
        args.inbox = (
            args.ledger.parent / workspace.inbox.name if paired_spools else workspace.inbox
        )
    if getattr(args, "answers", None) is None and hasattr(args, "answers"):
        args.answers = (
            args.ledger.parent / workspace.answers.name if paired_spools else workspace.answers
        )
    if args.command == "file" and bool(getattr(args, "status", False)):
        try:
            return cmd_file_status(ctx, args)
        except (LedgerError, OSError, UnicodeDecodeError) as exc:
            print(f"FAIL {exc}", file=sys.stderr)
            return 1
    if args.command == "set-header" and not any(
        value is not None
        for value in (args.status, args.blocked, args.root, args.entry)
    ):
        parser.error("set-header requires at least one field option")
    intent: LedgerCommitIntent | None = None
    if args.command in LEDGER_COMMIT_COMMANDS:
        target = (
            args.decisions
            if args.command in {"record-decision", "set-trailer"}
            else args.ledger
        )
        intent = LedgerCommitIntent(
            command=args.command,
            ledger=target,
            findings=args.ledger,
            decisions=args.decisions,
        )
        ctx.intent = intent
    holds_applied_answers = args.command == "apply-answers" and bool(args.hold_consumer_lock)
    command_result: int = 1
    if _invocation_persists(args):
        ctx.guarded_ledgers = {args.ledger: "findings", args.decisions: "decisions"}
    try:
        try:
            command_result = args.func(ctx, args)
        except (LedgerError, OSError, UnicodeDecodeError) as exc:
            print(f"FAIL {exc}", file=sys.stderr)
            command_result = (
                2
                if isinstance(exc, (PublishLockBusyError, LedgerDirtyError))
                else 1
            )
    finally:
        commit_result: LedgerCommitResult | None = None
        try:
            if intent is not None:
                try:
                    if holds_applied_answers:
                        commit_result, commit_failed = _commit_applied_answers(ctx, intent)
                        if commit_failed:
                            command_result = 3
                    else:
                        commit_result = _attempt_ledger_commit(ctx, intent)
                except Exception as exc:  # noqa: BLE001
                    # This is the final status-transparency boundary: arbitrary
                    # consumer hooks and diagnostics must never replace the command's
                    # return value, SystemExit, or unexpected exception.
                    # The one mode that owns a durability contract reports its failure.
                    with suppress(OSError, UnicodeError):
                        _warn_ledger_commit(
                            ctx, intent, f"unexpected commit helper failure: {exc}", None
                        )
                    if (
                        holds_applied_answers
                        and intent.replaced
                        and os.environ.get(LEDGER_COMMIT_ENV) != "0"
                        and command_result == 0
                    ):
                        print(ANSWERS_COMMIT_FAILED, file=sys.stderr)
                        command_result = 3
        finally:
            try:
                if intent is not None:
                    _release_commit_locks(ctx, intent)
            finally:
                ctx.intent = None

        try:
            if (
                intent is not None
                and commit_result is not None
                and commit_result.durable
                and intent.finalize is not None
            ):
                try:
                    finalization = intent.finalize()
                except LedgerReadRefused:
                    raise
                except Exception as exc:  # noqa: BLE001
                    # The ledger write is already durable, so whatever the
                    # finalizer raised — a defect included — is not hidden: its
                    # text goes into the warning below, beside the one command
                    # that recovers the claim. Propagating would lose that command.
                    finalization = f"exception: {exc}"
                if finalization not in {FINALIZE_OUTCOME_FINALIZED, FINALIZE_OUTCOME_NONE}:
                    # Whoever registers a finalizer registers the claim it releases.
                    claim = cast(Path, intent.claim)
                    print(
                        f"WARNING the ledger write for {_resolved_repo_path(intent.ledger)} "
                        f"after {intent.command} is durable, but the claim at "
                        f"{_resolved_repo_path(claim)} was not finalised: {finalization}; "
                        f"run {_finalize_claims_command(ctx, intent, claim)}",
                        file=sys.stderr,
                    )
        except LedgerReadRefused as exc:
            print(f"FAIL {exc}", file=sys.stderr)
            command_result = 1
        except Exception as exc:  # noqa: BLE001
            # The same status-transparency boundary as the commit above: the
            # ledger write is already durable, so a post-commit defect is
            # reported and never replaces the command's return value.
            with suppress(OSError, UnicodeError):
                if intent is not None:
                    _warn_ledger_commit(
                        ctx,
                        intent,
                        f"could not report the claim finalisation: {exc}",
                        None,
                        durable_head=(
                            commit_result.durable_head
                            if commit_result is not None and commit_result.durable
                            else ""
                        ),
                    )
        finally:
            _release_consumer_lock(ctx)
    return command_result


if __name__ == "__main__":
    raise SystemExit(main())
