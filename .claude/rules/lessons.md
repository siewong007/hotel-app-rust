# Lessons Log

Corrections and escalations, grouped by failure mode. This file is auto-loaded every
session — keep it lean. Append under the matching theme; add a theme only when nothing
fits. Format and triggers: `.claude/refs/maintenance.md`. Reconsolidate at >20 themes.

Consolidated 2026-08-02 from 66 dated entries (531 lines); original at
`.claude/backups/lessons.md.2026-08-02.bak`. Three-D/map-capture lessons moved on-demand
to `.claude/refs/webgl-scene-tracing.md`. No conflicts open: two former entries were
corrections to earlier ones, folded into themes 3 and 6.

---

## 1. This working tree is shared — attribute before you act

Multiple sessions have run in this tree at once and committed each other's work. Files
have reverted to byte-exact HEAD mid-session, a commit returned exit 0 and an echoed hash
but left no reflog entry, and `git status` has gone clean because another session's
commit absorbed 154 files including this session's.

- At the start of any sweep: `ps aux | grep "[c]argo\|[c]laude"` and `git status --short`. Any path already dirty or untracked belongs to someone else — never delete "dead code" from an untracked module, and never edit an already-dirty file without diffing it hunk by hunk first.
- Attribute every gate failure to a FILE before believing it: `grep -E "^\s+-->" clippy.txt | sort -u` and compare against what you touched. A failed `Edit` on text you just read means the file moved under you — re-read, don't force.
- `git diff --cached --stat` before committing is a snapshot, not a lock; another session can stage between the check and the commit (observed within one shell invocation). When `git status` shows another session's files, build the commit with plumbing against a temp index: `GIT_INDEX_FILE=<tmp> git read-tree <parent>; git update-index --cacheinfo …; git commit-tree; git update-ref`. Commit the blob you actually TESTED, not the working-tree file.
- After any commit that matters, verify persistence separately: `git cat-file -t <sha>`, `git merge-base --is-ancestor <sha> HEAD`, and the sha present in both `reflog` and `log`. If one is missing, check the working tree first — the content is usually still there and a plain re-commit fixes it.
- Use `git worktree add <scratch> HEAD --detach` for verification when the tree is mid-edit by someone else. Authoring tests in a shared tree compiles them against another session's uncommitted structs, which then fail `E0063` in a clean checkout.

**The working tree is also not what is deployed.**
A security audit called an unauthenticated `PATCH /api/bookings/{id}/pre-checkin` fixed
because grep found nothing in `routes/bookings.rs` — but that grep read a working tree
carrying an uncommitted deletion, and production deploys from `master`, where the route
was still live. An uncommitted fix is indistinguishable from no fix.

**Rule:** for any claim about what is deployed, read `git show <deployed-ref>:<path>` and
get the ref from the deploy workflow's trigger. Verify every "already fixed" claim with
`git log --all -S "<symbol>" -- <path>` before downgrading a finding.

**The local branch is also not `origin/master`.** Observed 2026-09-05: local `master` sat
`[ahead 2, behind 3]` — the 3 behind were PR #127, which had already shipped anonymous
booking, patch 0009 and `unpaid_hold_scheduler.rs`, while the 2 ahead were another session's
freshly written plan and spec **for that same, already-shipped feature**. A third session's
dirty `guest_booking/models.rs` added a test for `AnonymousBookingContact`, a type absent
from the checked-out tree and therefore uncompilable here.

**Rule:** run `git status --short --branch` (not bare `git status`) at session start and read
the ahead/behind counts. Before writing any plan, spec, or "this is missing" finding, check
`git log --oneline HEAD..origin/master` and `git ls-tree origin/master <path>` — the feature
may already be merged. A local file's absence proves nothing about the repository.

## 2. Verification commands lie — in this shell especially

Every one of these produced a green-looking result from a command that never ran or never
could fail:

- **Pipes eat exit codes.** `cargo clippy … | tail -30` reports tail's status. Never end a verification command in a pipe: run it bare, or `cmd > file 2>&1; echo "EXIT=$?"`.
- **`${PIPESTATUS[0]}` is empty in zsh** (it is `$pipestatus`), and an empty `EXIT=` reads as success.
- **A failed glob aborts the command in zsh.** Output containing "no matches found" means the command DID NOT RUN; its exit marker is meaningless. Use `grep -r --include="*.ext"`.
- **zsh applies history modifiers inside `"$var:h"`.** `git show "$R:hotel-app-be/x.rs"` with `R=origin/master` expanded to `originotel-app-be/x.rs` — zsh read `:h` as the dirname modifier, stripping `/master`. Quoting does NOT disable it. The error names a path you never typed, which reads like a missing file rather than a broken variable. Use `${R}:path`, or just write the ref literally.
- **zsh does not word-split unquoted `$var`.** `for t in "--test foo"; do cargo test $t; done` passes one argument containing a space; cargo errors before running. A bare `EXIT=1` with no test output or compiler error means the invocation was malformed.
- **`bun --cwd <dir> run <script>`** silently prints usage and runs nothing; the flag belongs after `run`.
- **`ssh` inside a script piped to `bash -s` eats the rest of the script.** A remote-provisioning script whose first command was `sudo ssh <host> 'install -d /opt'` ran that one command and exited 0 with no further output — ssh had consumed the remaining lines from stdin as its own. Silent, and looks like the script simply produced nothing. Use `ssh -n` (or `< /dev/null`) for every ssh call in a script that is itself being fed on stdin; rsync manages its own child ssh and is unaffected.
- **`pkill -f <pattern>` matches the shell running it.** `bash -c 'pkill -f "python3 -m http.server"; ...'` killed its own ssh session (exit 255) because the pattern appeared in that shell's own command line. The cleanup had actually worked; only the reporting died. Match on a bracketed pattern (`pgrep -laf "[h]ttp[.]server"`) or pkill by exact name.
- **macOS `tar -cf - .` piped to a remote `tar -xf -` ships AppleDouble junk.** `._Caddyfile` and friends land alongside the real files and the destination directory inherits the local uid (501). Use `COPYFILE_DISABLE=1`, or push single files with `ssh host 'cat > /path'`, which is cleaner for config anyway.
- **`cargo fmt -- <path>` formats the WHOLE crate.** Everything after `--` is passed to rustfmt as an *option*, not a file filter; cargo still enumerates every target. One such call reformatted 54 unrelated files in this tree — including a test file another session had open — and the noise is not whitespace-only (rustfmt reorders imports and rewraps signatures, so `git diff -w` still shows it). To format one file: `rustfmt --edition 2024 <path>`. If it has already happened, revert by exclusion (`git diff --name-only | grep -v <your files> | tr '\n' '\0' | xargs -0 git checkout --`) and never `checkout` a path that was dirty before you started. *(Updated 2026-09-25: both crates are now rustfmt-clean and CI runs `cargo fmt --check`, so on a committed tree a whole-crate `cargo fmt` rewrites only unformatted uncommitted work — normally just yours. Run it before pushing; the one-file recipe still matters when another session's dirty files share the tree.)*
- **A check that cannot fail is worse than no check.** "Zero `Skipping` lines in the output" was proposed here as proof tests ran — but libtest captures stderr for passing tests, so a fully-skipped run prints zero such lines and exits 0. Before trusting any "grep the output for X" assertion, confirm X would actually appear on the failure path.
- **`a && b` is not an assertion in a workflow `run:` block.** The default shell is `bash -e`, and errexit ignores a failure anywhere left of the final `&&`/`||`, so the staging-seed CI step's `test "$first" -gt 0 && test "$first" = "$second"` passed with zero bookings (2026-10-05). Assert with standalone commands or `cmd || { echo "::error::…"; exit 1; }`, and prove each guard fails on a bad input before trusting it.
- **`vitest run <path>` filters TEST files by substring, so a source path matches nothing.** A mutation check passed the component (`…/SettingsPage.tsx`) instead of `…/SettingsPage.test.tsx`; vitest printed "No test files found, exiting with code 1", and that exit 1 read as "mutant killed" (2026-10-04). Run an unmutated control that must pass first, and require each mutant to fail AT a named assertion.
- **Never identify a CI/deploy run by workflow name plus recency.** `gh run list --json name` + `.[0]` returns the PREVIOUS deploy, so the watcher reports success one second after a push. Filter on the full `headSha` you pushed.
- **Never accept a subagent's verdict on a gate it ran.** A haiku gate agent reported "10 ignored tests passed, remove the `#[ignore]`s"; re-running by hand gave exit 101 with 0 passed. Re-run the load-bearing command yourself when the conclusion decides whether to ship.
- **A Node script can exit 0 having done nothing on this volume.** ``if (import.meta.url === `file://${process.argv[1]}`) main()`` never matches when the path has a space: `import.meta.url` is percent-encoded (`APPLE%20EXTERNAL%20SSD%20`), argv is not. The Salim Inn perf harness (`perf/run.ts`) "finished" in 0.2 s with no output and no report (2026-09-30). Compare `fileURLToPath(import.meta.url)` with `path.resolve(process.argv[1])`, and treat a run that ends too fast to have worked as not run.
- **A truncated search cannot prove absence.** A 2026-09-25 review told the user "no page ever sets its own title" from `git grep 'document\.title' … | head -6` — the six hits shown were print templates, and `router/RootLayout.tsx:60` and `guest/GuestRootLayout.tsx:47` were cut off. The same review called a missing startup pool guard a gap without reading the `main.rs` block that already enforces it. Before any "X is missing / nothing does Y" claim, rerun the search untruncated (or `-c` to count) and read the code path that would contain it.

### Green gates prove less than they look like they prove

- **`cargo test --all-features` exits 0 with every money test skipped, and RUN COUNT DOES NOT DETECT IT.** *(Corrected 2026-09-15 — this entry previously said "assert the RUN COUNT"; that advice was backwards and is the reason it is called out here.)* The PG-gated files early-return when `DATABASE_URL` is unset, and **libtest counts an early return as a `pass`** — so removing the database makes the total go **UP**, not down. Measured on master (`923c12bfd`), no `DATABASE_URL`: **1,317 passed / 0 failed / 1 ignored across 54 binaries, exit 0**, of which 958 were the `src/` unit tests counted twice (`main.rs` re-declared every module, so lib and bin each reported 479). **Half-superseded 2026-09-19:** `main.rs` now links the lib, so the bin contributes **0** unit tests (measured: `--lib` 509 passed, `--bins` 0). A no-DB total well BELOW the old 1,317 is now expected and is NOT evidence that tests were lost — the skip-counts-as-pass trap this entry is really about is unchanged. The tell is per-suite wall-clock. *(Re-measured 2026-10-05: `payment_characterization` reports **48 passed in 0.00s** with no database and the **same 48 passed in 3.45s** against a scratch one — its two fix-gated tests were fixed and un-ignored in September, so the counts are now identical and only the time tells the runs apart.)* Judge by wall-clock + per-suite counts, or run `-- --nocapture` and grep for `skipping` — but several suites (`consent_gate`, `checkout_receipt`, `email_verification`, …) return without printing, and `distributed_state` also skips silently on an unreachable server, so zero hits is not proof. An exit code is not evidence here, and neither is the total.
- **`cargo check` does not compile `tests/`.** After changing any `pub fn` signature, run `cargo test` or at least `cargo check --tests`.
- **`clippy --all-targets` is NOT a superset of plain clippy.** *(Rewritten 2026-09-19 — the premise changed.)* `main.rs` USED TO re-declare every module instead of using the lib, so the crate compiled twice and `dead_code` applied in full to the bin copy. It now `use`s `hotel_app_be` and the crate compiles ONCE: measured A/B on the same leaf-file edit, `cargo check --all-features` went **8.75s → 5.98s** (median of 3 each), and incremental build+link after touching `main.rs` **22.8s → 12.9s**. **The bin-target `dead_code` signal is therefore GONE, not merely quieter** — every lib module is `pub`, so its items are externally reachable by construction. This was a deliberate trade, taken after confirming plain clippy reported **zero** dead-code findings at the time, so no existing finding was lost; what is lost is future detection. A qualified grep across `tests/` is now the only guard before deleting a suspected-dead item. CI runs `cargo clippy --all-features -- -D warnings` with no `--all-targets`, and that still passes. **`--all-targets` was ALREADY red on committed code** before this change — 9 style errors in `tests/distributed_state.rs` (`manual RangeInclusive::contains`, `assert_eq!` with a literal bool), verified byte-identical with the old and new `main.rs`, so do not attribute it to the thin bin. Copy CI's command string character for character.
- Corollary for dead-code sweeps: a `dead_code` warning is evidence about the BIN only. Before deleting, grep `tests/` for the QUALIFIED form (`BookingRepository::method`, `use hotel_app_be::`) — un-qualified name greps collide on `check`, `create`, `limit`, `room_number`. If a test owns it, keep it with `#[allow(dead_code)] // used by tests/<file>.rs`.
- The SQL baseline is an opaque `include_str!`: compilation, clippy, and the full suite all pass on a baseline that cannot install.

## 3. Schema changes: know who applies the file

- **Only the patch catalog is applied; loose SQL is still dead.** A `0002_*.sql` written to a plan's "forward-only migration" convention was inert because CI, deploy, `sync-desktop-resources.mjs`, and `postgres.rs` all hardcoded `0001_v1_baseline.sql`. *Superseded 2026-08-21:* `database/postgres/patches/` now exists and IS applied — by `apply-patches.sh` (`make db-patch`, deploy) and `src-tauri/src/postgres/patches.rs` (desktop). The underlying rule is unchanged: nothing discovers files. A patch runs only if it has a row in `patches/manifest.tsv` with a matching `sha256:` checksum and a contiguous version. Before writing any schema change, `grep -rn "<filename>" .github/workflows hotel-desktop/scripts hotel-desktop/src-tauri/src hotel-app-be/database`; if nobody reads it, the SQL is dead however correct it is. Shipped versions/checksums are immutable — `_begin.sql` aborts on a mismatch, so ship a new version, never an edit.
- Additive changes go into the baseline (fresh installs) PLUS an idempotent patch (live databases). New columns must be declared LAST in their `CREATE TABLE` — `ALTER TABLE ADD COLUMN` lands at the last attnum, so any other placement makes fresh and patched schemas diverge forever. New indexes go in the index section in pg_dump NAME order.
- **The baseline is pg_dump-shaped: table bodies, then PKs, then FKs.** An inline `REFERENCES` added next to its `CREATE TABLE` fails at statement 1 (`no unique constraint matching given keys`). Write new tables in three places.
- **Convergence proof, required:** scratch-install the new trio; scratch-install old trio + patch; `pg_dump --schema-only --no-owner --no-privileges` both; strip pg_dump 18+'s random `\restrict`/`\unrestrict` lines; the diff MUST be empty. Check the dumps are non-trivial first (line count + grep the new object in BOTH) — two failed dumps also diff to zero. This is the only check that caught a dropped `COMMENT ON COLUMN`. Mirror the result into `hotel-desktop/src-tauri/database/postgres/` (byte-identical copies).
- **Objects referenced by runtime SQL must exist in the baseline.** `room_events`, `room_history`, and `two_factor_challenges` were queried by shipped code with zero `CREATE TABLE` anywhere; `sync_all_room_statuses()` had zero definitions in all of git history and its endpoint 500'd since birth. Extend this to FUNCTIONS: grep every `FROM some_fn()` for a matching `CREATE FUNCTION`, and `git log -S <name>` to check it ever existed.
- **Bootstrap data:** a table read with `fetch_one` and never written by any handler is bootstrap data. The loyalty tiers/rules rows were lost in the SQLite removal, so a fresh install had a dead loyalty module while the dev DB kept working. Grep `seed.sql` for it, and `git log -S "INSERT INTO <table>" -- "*.sql"` for a version dropped in a past migration. When seeded ids are compared with `<=`/`>=` in Rust, insert one statement per row in rank order — a set-based `VALUES` insert does not preserve order.
- **`seed.sql` is one self-validating transaction** (lines 12–1738, verified 2026-12-05) with an in-transaction DO block that RAISEs on missing expected records; appending after `COMMIT` fails. Adding a system permission/route/action touches ~6 lists, and `valid_action` is defined five times. **Correction to an earlier lesson: seed.sql does not DELETE obsolete system permissions — it copies them to `app.invalid_data_quarantine` and leaves them in place.** `expected_system_permissions` is a must-exist checklist only. Before deleting any `permissions` row, check both `ON DELETE CASCADE` FKs (`role_permissions`, `user_permissions`) — deleting drops per-role AND per-user grant history.
- Write patches in the baseline's own expression spelling (`(status)::text = ANY (ARRAY[…])`, not `status IN (…)`) or the difference shows up forever as fake drift. Seed rows needing an audit user must resolve it (`SELECT id FROM users WHERE username='admin'`), never a literal id — the seeded admin is 1000, not 1.
- Legacy schemas are unsupported: export data and rebuild from the current baseline rather than mutating in place.
- **A CRLF checkout silently disables the entire patch catalog on Windows.** `core.autocrlf=true` with no `.gitattributes` checked every `*.sql` out with CRLF; both executors hash raw bytes (`patches.rs:317`), so all seven manifest checksums failed, the runner aborted at 0002, and a desktop DB sat on `v1-baseline` from 2026-07-17 while the shipped backend had moved on. Symptom was `POST /api/payments/record-payment -> 500`, `column "idempotency_fingerprint" does not exist` — patch 0003 never applied. `.gitattributes` now pins `*.sql`/`*.tsv` to `eol=lf`; verify with the manifest checksum loop, never by eye. The installer copies the working tree, so a CRLF tree ships CRLF patches.
- **CRLF also gets baked into stored function bodies, and exact-match preflights then never pass.** `pg_get_functiondef` replays `prosrc` verbatim, so a baseline installed from a CRLF file leaves CR bytes in the body forever; `sync_room_status_with_booking()` was byte-identical to patch 0005's `current_definition` except for 73 CR bytes, and 0005 raised instead of no-opping. Constraints and indexes are immune (pg regenerates them from the parse tree) but hit the sibling problem — spelling. Three `email_deliveries` CHECKs were semantically identical to 0008's `*_old` constants yet rendered `ARRAY[...]::text[]` instead of per-element casts, and 0008 raised. Fix both by rewriting the object into the patch's exact expected text, then re-running; never edit the shipped patch.
- **The V1 baseline checksum is a frozen lineage token, not a file hash.** It looks like
  `sha256:1149266e…` and a plan said to "recompute the baseline sha256 and replace it" — but
  `seed.sql` WRITES that literal into `hotel_schema_revisions` and `_begin.sql` compares the
  DB's recorded value against the same literal. Nothing hashes the file. It was set once in
  `8bed05c5` and never moved, while the baseline file itself changed many times (its real
  sha is now completely different). Rotating it would make every installed database fail
  `unsupported V1 baseline checksum`, blocking the whole catalog — and desktop treats that as
  fatal, so the app goes offline. Leave it alone; verify with `git log -S` before "fixing" it.
- **`ALTER TABLE … RENAME COLUMN` does not carry every dependent object, and only a pg_dump
  convergence diff finds the ones it misses.** Renaming `guests.full_name` → `nick_name`
  looked complete and passed every test, but the fresh-vs-patched dump differed twice:
  PostgreSQL 19 keeps the GENERATED NOT NULL constraint's old name
  (`guests_full_name_not_null` vs a fresh install's `guests_nick_name_not_null`, renamable
  with `ALTER TABLE … RENAME CONSTRAINT`), and the SQL/PGQ `PROPERTY GRAPH` the baseline
  then carried stored the exposed PROPERTY NAME, so it silently re-rendered as `nick_name AS
  full_name` — no ALTER renames a property, so the graph had to be dropped and recreated.
  Views are the exception: they track by attnum and re-render themselves. (The graph itself
  is gone since patch 0015, because 19beta4 reverted SQL/PGQ; if one is ever re-added,
  pg_dump sorts its properties by name.)
- **A preflight RAISE takes the whole app down, not just the patch.** Desktop startup treats patch failure as fatal, so the sidecar never launches and the app is fully offline until the catalog completes. Budget for that before restarting a live machine, and expect one restart per drifted object: each run surfaces only the next failure.
- **The desktop mirror is a manual copy, and nothing in CI notices when it rots.** Found 2026-09-15: `hotel-desktop/src-tauri/database/postgres/` was still frozen at `77001d419` ("fold patch catalog into baseline; reset manifest to empty") — a baseline predating `deposit_forfeited`, an EMPTY `manifest.tsv`, and **zero patch files** — while the backend had since shipped patches 0002 and 0003. A desktop install therefore applied no patches at all and silently lacked both changes. The first read of this was wrong in the reassuring direction: "patch 0002 accepts the older definition, so it converges" is only true if the patch file is in the bundle, and it wasn't. The desktop `cargo check` CI job builds against *placeholder* resources, so nothing anywhere compares the two trees. **Rule:** after any change under `hotel-app-be/database/postgres/`, run `bun run sync:resources` from `hotel-desktop/` and verify with an md5 loop over baseline, `seed.sql`, `manifest.tsv`, `_begin/_end.sql`, and every manifest-listed patch — plus a shasum check that each patch matches its manifest checksum. Never conclude "the patch converges it" without first confirming the patch file exists on that side. *(Updated: CI now enforces parity via the `db-mirror` job / `make db-mirror-check`, so skipped syncs fail CI rather than shipping silently.)*
- **A prerelease engine can take features back.** PostgreSQL 19 Beta 4 (2026-09-24) reverted SQL/PGQ, `SPLIT/MERGE PARTITION`, `FOR PORTION OF` and `pg_get_{role,tablespace,database}_ddl()`. The report that reached us (2026-10-05) named only SQL/PGQ, which broke fresh installs at `CREATE PROPERTY GRAPH`; the baseline also used `SPLIT PARTITION`, but behind `EXECUTE` in `ensure_audit_logs_partition`, so it still installed and failed only at runtime (replaced by patch 0016, which rebuilt the DEFAULT partition; patch 0021 then moves only the late month: detach the default, create the month, move its rows, reattach). beta3 and beta4 both report `server_version_num` 190000, so no version check tells them apart. **Rule:** on every beta/RC/GA image bump, read the release notes' revert list, grep the baseline, patches and `src/` for each item, and run baseline + seed + catalog on the new image before trusting it. A patch that must stay parseable where a feature is missing needs a catalog probe plus `EXECUTE`: PL/pgSQL syntax-checks static statements when a DO block compiles, even in a branch that never runs (patch 0015). Grep the statement's own syntax, not the release notes' wording: a 2026-10-05 docs pass grepped `SPLIT PARTITIONS` (the notes' plural) and reported no use, while the code said `SPLIT PARTITION`.
- **A deployed definition-guarded patch pins the baseline too.** Patches run on fresh installs as well as live ones, and a converge patch that guards on an exact `pg_get_functiondef` refuses every body but the old and its own. Once 0016 was deployed (immutable: rewriting it trips the recorded checksum on every live database), a fresh baseline carrying a newer `ensure_audit_logs_partition` would make 0016 raise on every new install. **Rule:** to change an object an earlier guarded patch owns, leave the baseline on that patch's definition and ship a new patch guarded on it (0021), and say so in a comment beside the baseline object. Never edit a patch whose revision is already recorded anywhere; check `hotel_schema_revisions` on staging and prod first. The same freeze applies to helpers: 0022's TRUNCATE-guard helper is called next to `ensure_audit_logs_partition()` (by partition upkeep, the seed bin and the install loop), not inside it. Before editing a baseline object, `grep -rl "<object>" hotel-app-be/database/postgres/patches`; if a patch guards it, hook in beside it.

## 4. sqlx type mismatches are runtime-only, and they travel in packs

This codebase uses plain `sqlx::query()`, not the checking macros, so a Rust-type/column-type
mismatch compiles cleanly and fails in production. Found four separate times:

- `NaiveDateTime` against a `DATE` column broke invoice generation AND payment recording for 4 days.
- `Option<Vec<String>>` against `jsonb` made rate-plan creation fail on *every* call regardless of input — the Option-ness looks like it should matter and doesn't.
- `array_to_json` (a SQLite-era shim) bound a JSON string against `users.two_factor_recovery_codes text[]`, breaking 2FA enable, recovery-code regeneration, and the recovery-code disable branch.
- `Row::get::<NaiveDateTime>` (get, not try_get) in `repositories/analytics.rs` panicked on timestamptz columns the coupling audit had scoped out.

**Rules:** when fixing one, grep the **column names** across all of `src/` — not the struct
name, not the module you think owns the domain. Any new `FromRow` over date/timestamp/
numeric/array columns needs one live-PostgreSQL test that actually fetches it. Never trust
a String/f64 double-fallback around a `numeric` column: sqlx decodes numeric as
`Decimal`-or-nothing, so `.unwrap_or_else(|_| "0")` after two failed attempts is "always
zero, silently". Any change retyping decoded columns must ship a startup schema guard —
mapper `.ok()` fallbacks turn a mismatch into epoch dates and wrong balances instead of an
error, so "it boots and tests pass" proves nothing about unpatched deployments.

**`#[sqlx(default)]` is the same silent fallback, at the column level.** A `FromRow`
field marked with it reads false/None whenever a query leaves its column out.
`User.is_super_admin` came back false on every sign-in response, because the password,
passkey, refresh and access-snapshot lookups each selected their own column list.
So the app never showed super admins their controls; fixed in #262 by sharing
`users::repository::USER_COLUMNS`. When a struct has defaulted fields, grep every
`query_as::<_, T>` for the column, or make the queries share one list.

## 5. Rust name resolution and silent-SQL traps

- **A file-local `fn` silently shadows an imported one of the same name.** `repositories/rate.rs` defined a private `row_to_room_type` that won over the correct `models::row_mappers` version for every unqualified call in that file — no ambiguity error, Rust prefers the local item. Room-type prices decoded as 0 everywhere. Grep `fn row_to_<type>` repo-wide, not just the domain module. (Note `rooms_queries.rs:74` has its own copy that is CORRECT — a duplicate, not a bug.)
- **Count placeholders against `.bind()` calls** after moving or writing raw SQL. A `room_history` INSERT declared 6 columns / `$1..$6` with 5 binds; check, clippy, and 200+ tests all passed.
- **A validation guard must precede any unconditional push to the collection it counts.** `if updates.len() < 2` after unconditionally pushing `updated_by`/`updated_at` can never fire, so an empty update returned 200 instead of 400. Both sibling repositories already used `is_empty()` before their pushes — grep siblings before designing a fix.
- **`let _ = sqlx::query(...)` inside a Postgres transaction is not "best effort".** A failed statement aborts the whole transaction; the error resurfaces on the NEXT statement as a confusing unrelated failure. Use a SAVEPOINT or propagate.
- **`setval()` survives ROLLBACK.** Lowering a sequence inside a transaction that later fails leaves it under the rows the rollback restores: a forced mid-run seed failure left `users_id_seq` at 800000 under users 800001–800020, so the app's next insert would hit a duplicate key (2026-10-05). When a sequence reset must be undone with its transaction, use `ALTER SEQUENCE … RESTART` (transactional; later `setval`s in the same transaction then roll back too).
- **Never alias a computed column to an existing column's name.** `AS payment_date` shadowed the real user-supplied `customer_ledger_payments.payment_date`, hiding recording-date vs business-date entirely.
- **Check for INSERT-only derivation triggers before wiring a column into an UPDATE.** `customer_ledgers.net_amount` is written by a `BEFORE INSERT` trigger with `IF NEW.net_amount IS NULL`, so it silently desynced on every amount edit. And a derived SET clause must never reference a column the same statement assigns — SQL evaluates every SET expression against the OLD row. Emit each input as its own `$N` (changed) or a bare column name (unchanged).
- For an N-args → param-struct refactor, destructure (`let Struct { a, b, .. } = values;`) as the first line and leave the body byte-identical: the bind chain cannot drift and a missed field is a compile error. Machine-diff every call site against its HEAD version; tests pass regardless of which argument landed in which field.
- **A statement-level trigger on a partitioned table fires only for statements that name the parent.** `audit_logs`' append-only guard was one, so `DELETE`/`UPDATE`/`TRUNCATE` naming `audit_logs_2026_10` or `audit_logs_default` went straight through (2026-10-06). PostgreSQL clones row triggers onto partitions, never statement triggers, and TRUNCATE triggers are statement-only. A BEFORE ROW trigger that returns NULL silently skips the row, so reusing a statement-trigger body (`RETURN NULL`) per row turns an escape hatch into a no-op without any error.
- **A baseline-only schema change never reaches a live database — check the live catalog, not the repo.** The `audit_logs` append-only guard was added to the baseline on 2026-09-13 (`5c4f29d73`) with no patch, so production and staging (installed 2026-07-18) ran for a month with no `prevent_audit_log_mutation()` and no trigger at all, while every CI database had both; nothing failed because nothing tests a long-lived database. Found 2026-10-12 by a rolled-back DELETE that succeeded on staging; patch 0022 installed it. **Rule:** for any guard/constraint/trigger you rely on, verify it on prod and staging (`pg_trigger`, `pg_proc`) as well as in tests; `schema-inventory.sql` lists functions but not triggers.
- **Hard-deleting audit rows (or a user who has audit rows) now needs the escape hatch, one transaction at a time.** Since patch 0022, UPDATE/DELETE/TRUNCATE on `audit_logs` or any partition raises `audit_logs is append-only` on every database, and so does deleting a `users` row that audit rows reference (`ON DELETE SET NULL` is an UPDATE on `audit_logs`). Staging test cleanups that remove temp users and their audit rows must run as `BEGIN; SET LOCAL app.allow_audit_mutation = 'on'; DELETE FROM audit_logs WHERE …; DELETE FROM users WHERE …; COMMIT;` — `SET LOCAL`, never a session-level `SET` on a pooled or long-lived connection, and never against production. A data-transfer restore is unaffected (it disables user triggers on the tables it replaces).

## 6. Test fixtures against one shared, persistent database

- **`cargo` runs test fns in one binary concurrently.** Two scenarios sharing fixture id `920_010` produced "state I just wrote reads as unwritten" (login reads the user row twice, so a concurrent reset landed between the reads). Grep the whole file for EVERY fixed id you intend to use — including actor ids, which are easy to miss — and grep `tests/` repo-wide PER TABLE for cross-file collisions.
- **Cascade is per-FK, never per-table.** `room_history.room_id` cascades from `rooms`; `room_history.changed_by` → `users` does NOT. Deleting a fixture ACTOR is FK-pinned by rows the status triggers wrote behind the test's back. Before deleting a fixture user, list its inbound FKs (`grep -E "REFERENCES public.users\(id\)" 0001_v1_baseline.sql | grep -v "ON DELETE"` — 38 today) and delete what the test can populate. Functions scoped to a whole table (`sync_all_*`, night audit) write rows for NON-fixture ids, so cleanup must key on the actor, not `room_id`.
- Any test mutating `bookings.status` or `rooms.status` writes `room_status_change_log` via trigger; its cleanup must delete those rows. Fixed-id fixtures must upsert-reset state rather than plain-INSERT behind a best-effort `.ok()` delete, or a blocked delete leaves stale state.
- **A crashed run poisons the DB** for every later run. When the full suite fails mid-session, first check whether the failing file is untracked/new (`git status --short <file>`) — a never-green brand-new test is a concurrent session's WIP, not your regression. Skip it by name and verify the rest.
- **Never run two vitest suites concurrently in this tree.** Overlapping runs starve the 5s timeout: one measured run went 9 failures → 46 failures across untouched domains, with import phase 145s vs 4.9s quiet. Timeout-heavy failures in tracked, green-committed tests are load flakes until reproduced on a quiet machine (quiet rerun: 776/776).
- **Backend tests can run on a Windows checkout — build a scratch database, never point `DATABASE_URL` at the live hotel DB.** `createdb hotel_app_test` on the embedded cluster (`hotel-desktop/src-tauri/pgsql/bin/psql.exe -h 127.0.0.1 -p 5433 -U hotel_admin`, password in `%LOCALAPPDATA%\HotelApp\postgres-password.txt`), then apply the baseline, `seed.sql`, and **every patch listed in `patches/manifest.tsv`** in order; they apply clean on a fresh baseline, so a preflight RAISE means the TARGET database has drifted, not that the patch is wrong. (**Corrected 2026-09-15:** this used to read "patches 0002–0009 … all nine". The 1.2–1.23 lineage was folded into the baseline in `77001d419` and the catalog republished from empty; it has grown again since — versions 2–17 on 2026-10-06 — and the baseline lives at `database/postgres/migrations/0001_v1_baseline.sql`. Read the manifest, never a remembered patch range.) Export `postgres://hotel_admin:<pw>@127.0.0.1:5433/hotel_app_test` and the integration suites run for real (payment_characterization: 48 passed in a few seconds, not 0.00s). Two targets never compile here — `postgres_patch_catalog` and `postgres_patch_lifecycle` use `std::os::unix` — so `cargo test --all-features` always fails on Windows; iterate `--test <name>` and skip those two. `openapi_drift` was previously failing on a clean tree (`/health` vs `/api/health` in `docs/api/openapi.json`); the spec was regenerated with the sanctioned command in 4836a846 and PR #127 merged green, so treat that note as PROBABLY RESOLVED and re-verify before blaming it — either way, verify a failure against a stashed tree before believing it is yours. Drop the scratch DB when done.

- **On macOS, the desktop bundle's own PostgreSQL makes a scratch database in seconds — no Docker.** `hotel-desktop/src-tauri/pgsql/bin/` (19beta2) has `initdb`/`pg_ctl`/`psql`: `initdb -D <scratch>/data -U hotel_admin --auth=trust`, then `pg_ctl -D <scratch>/data -o "-p 55432 -c unix_socket_directories='' -c listen_addresses=127.0.0.1" -w start` — the session scratchpad path exceeds macOS's 103-byte Unix-socket limit, and the server refuses to start (`could not create any Unix-domain sockets`) unless sockets are disabled. Apply baseline + `seed.sql` + `./database/postgres/apply-patches.sh` with that bin dir first on `PATH`; `pg_ctl stop` and delete the directory afterwards (2026-10-05).

## 7. Characterization tests must assert CORRECT values

Three self-verifying sonnet agents wrote a money test net; a fresh opus reviewer told to
REFUTE found 12 issues, two money-critical — one test blessed an unbounded deposit refund
on a booking with zero deposit, another pinned a reversal row that doubles reported
billings and invents collected cash.

**Rules:** a test that pins a bug passes forever. Where behavior is wrong, write the
correct assertion and `#[ignore]` it naming the pending fix — then verify DIRECTIONALITY
by running `-- --ignored` and reading each failure message (it must fail at its intended
assertion, not at fixture setup). Prove any regression test is non-vacuous by reverting
the fix (`git apply -R`) and confirming it goes red at your assertion. Clean up fixtures
BEFORE any assertion that can panic. Never let the agent that wrote a test certify it, and
never use haiku for a ship/no-ship judgement.
- **Before "fixing" a rule that rejects valid-looking input, find the test net behind it.** The 409 "Transaction reference was already used with different payment data" looked like over-strict validation on a free-text memo box, and booking-scoping it was written, compiled, and clippy-clean before four concurrency tests turned up (`payment_characterization.rs` ~1672/1749/1822/1930) proving global scope is a deliberate money control: one inbound payment must not be credited to two bookings. The signal was reaching for "delete the tests that disagree". Grep the test tree for the invariant BEFORE changing it, and re-ask the user once its real cost is visible — the first answer was given without it. What was genuinely broken was narrower: the create path deliberately excludes pre-idempotency rows (`idempotency_fingerprint IS NOT NULL`) and the edit path did not, so all 707 historical reference values blocked edits, untested. Cryptic-but-correct guards are better fixed by naming the owner in the message than by loosening the rule.

## 8. Delegate by cost tier, and verify producer against consumer

- A 8-agent fan-out inheriting the session's top-tier model burned ~713k tokens and died on the monthly spend limit with zero results. Re-run with explicit per-stage tiers (haiku to gather, opus/sonnet to judge) it completed 10/10 — and the opus adjudicator caught haiku fabricating evidence details. Always set `model` explicitly per stage and open with a trivial haiku canary that aborts the run if it returns null.
- When two agents build artifacts where one consumes the other's, self-verification of each half is not sufficient: derive the requirement from the CONSUMING code (grep its call sites) and cross-check at the end. A provisioning script bundled only the binaries the old code invoked while another agent concurrently added `pg_restore`.
- Before implementing any tracker/backlog line, grep-verify its factual claim. In one sweep 11 of ~25 items were already done, and a P0 claim ("13 payments handlers lack `check_permission`") was false — implementing it would have produced duplicate guards.

## 9. Refs and docs rot silently; verify anchors before use

`booking-workflow.md` and `ledger-workflow.md` described logic in handler files a refactor
had reduced to thin wrappers — anchors off by 600+ lines, in a different file. Nothing
links a ref to the code it describes.

**Rules:** treat CLAUDE.md/refs environment and architecture claims as hints, not facts —
grep before repeating them (a documented wildcard-CORS claim about desktop mode was wrong;
a plan's claim that CORS needed `allow_credentials` was already done). Any session doing a
large repository-layer refactor greps `.claude/refs/*.md` for the old file's name and fixes
stale refs in the same commit. Never trust a lessons.md claim about what a SQL bootstrap
file does without re-grepping the statement it names.

## 10. Auth transport changes: grep the response type, check every origin

- Any handler returning `AuthResponse`/`RefreshTokenResponse` mints a session and must set the cookie — grep the RESPONSE TYPE, not the endpoint named in the spec. Passkey login (`services/passkey.rs`) builds one too, and scoping a fix to the password path would have left it leaking the refresh token in the JSON body.
- A cookie change must be checked against EVERY origin consuming the API. The Tauri webview loads from `tauri://localhost` while the sidecar is `http://127.0.0.1:<port>` — a different origin, so `SameSite=Strict`/`Lax` cookies are never sent and desktop cannot restore a session after restart (accepted by the user as the price of removing the XSS risk). A curl cookie-jar test cannot catch this; state which origins were and weren't exercised.
- Default to `SameSite=Lax` for refresh/session cookies: Strict is a documented WebKit risk for a cookie the SPA must send on the first request after a top-level navigation. Existing users keep the old cookie until they re-login.
- `Secure` cookies are accepted over `http://localhost`, so the same-origin Vite proxy works in dev with no `cookieDomainRewrite`.

## 11. "Only happens in browser X" — check which server that browser is hitting

A bounce off `/admin-portal` was blamed on Safari SameSite behavior. The user's bare
`localhost` (no port) meant :80 — on this machine the **docker frontend container**, a
stale half-up stack with the backend exited and no Caddy, so no browser could
authenticate. All verification had run against Vite on :3000.

**Rule:** `lsof -iTCP:80 -sTCP:LISTEN` + `docker ps -a` before any client-side theory.
The public site has the same trap: `hotel-web-fe` builds three documents (`index.html` staff,
`guest.html`, `salim-inn/index.html` marketing), and `nginx.conf`'s `location = /` 302s any
cookie-less visitor — every crawler and link previewer — to `/salim-inn/index.html`. A review
judged saliminn.my's SEO from `index.html`'s placeholder title; crawlers never see that file.
Check what the public gets with `curl -sI https://saliminn.my/` (no cookies), then read the
document it lands on.
(One genuinely Safari-specific trap does exist — GPU-promoting fixed UI over a canvas;
see `.claude/refs/webgl-scene-tracing.md`.)

## 12. Desktop packaging: version truth lives in code, and the CSP is real

- A bundled-runtime version required by `postgres.rs` constants must be enforced by the PACKAGING path, not just at app runtime — a warn-and-continue provisioning fallback shipped a wrong-version tree for 9 days. Distinguish "confirmed wrong" (exit 2, hard-fail) from "unverifiable" (exit 1).
- Bundled binaries must not retain absolute build-machine paths. `provision-pgsql.mjs` now copies external dylibs in-tree, rewrites refs to `@loader_path`-relative, re-points absolute symlinks, codesigns each touched file, and asserts zero external refs. Proof is: rename the source prefix away, run the full initdb/start/CREATE EXTENSION/pg_dump cycle from the bundle, rename back. (`DYLD_PRINT_LIBRARIES` does not reach the postmaster through `pg_ctl` — SIP strips `DYLD_*`; run `bin/postgres` directly.)
- **Any inline `<script>` is dead code under the packaged CSP** (`script-src 'self'`, and Tauri only nonces `script[src^='http']`). Two inline blocks shipped through `vite build` and silently never ran in the desktop webview. Browser serving sends no CSP header, so nothing ever flagged it — test against the PACKAGED app.
- A desktop DB that starts cleanly is NOT schema-current. Validate schema-critical objects before launching the sidecar.
- Windows: any `spawnSync(cmd, args, {shell:true})` with a path argument must quote it (a user directory with a space breaks it). "Rolldown failed to resolve import X" is a stale `node_modules` signal, not a config problem.
- For npm/crate paired ecosystems (tauri), pin the npm side to the crate's major.minor whenever `Cargo.lock` moves — the CLI hard-errors on drift. When a CI step builds against Homebrew libs, add flags for EVERY keg-only formula it links (icu4c, openssl@3, lz4). A workflow whose later steps have never executed fails once per step; budget dispatch iterations.
- To test a CI desktop artifact locally: sync `src-tauri/{pgsql,database}/` into `target/release/` first (the copy there can be stale), use a scratch HOME, disable the shell sandbox for the GUI (no WindowServer access otherwise), free port 5433 after checking who owns it, use ≥60s HTTP timeouts under build load, and `pg_ctl stop` the embedded PG after killing the app.

## 13. Frontend gates and tooling specifics

- **ky 2 pre-consumes the error body.** Hooks moved from positional args to one state object (`beforeRequest`/`afterResponse`/`beforeError`), `prefixUrl` became `prefix` (now tolerant of a leading `/`), and `BeforeErrorState` has no `.response` — narrow with `isHTTPError(error)`. The silent one: `HTTPError` populates `error.data` by reading the body, so the old `response.clone().json()` typechecks and throws at runtime, dropping every server-supplied API notification message. Read `error.data` instead.
- **That same read had spread to ~70 sites, and their tests could not catch it.** Every `*.service.ts` wrapped it as `await error.response.json().catch(() => ({}))`, so `errorData` was ALWAYS `{}` and users always saw the generic fallback ("Failed to update room") instead of the server's reason. Fixed with `readErrorData(error)` in `src/api/client.ts`; an eslint `no-restricted-syntax` rule now bans `*.response.json()` repo-wide. The reason it survived so long: the fixtures. A fixture that sets `.data` but leaves the response stream READABLE (a hand-rolled `Object.create(HTTPError.prototype)` with `json: () => Promise.resolve(body)`, or a real `Response` that is never read) lets the buggy code pass — 29 tests asserted the exact server message and proved nothing. Build ky errors with `src/api/testSupport/httpError.ts`, which sets `data` AND consumes the stream (`void response.json().catch(...)` marks `bodyUsed` synchronously); it has its own test asserting `bodyUsed === true`. Verify any fix here by reverting the production line and confirming the tests go red AT the message assertion.
- `bun run typecheck` and `bun run test` are independent gates and vitest is the weaker one: it transpiles without type information, so code using APIs newer than the configured `lib` passes tests and fails `tsc`. Run typecheck after adding tests. (**Corrected 2026-09-15:** `tsconfig.json` is now `target`/`lib` **ES2024**, not ES2020 — `.at()`, `Object.groupBy` and `findLast` are all legal today. The gate-independence rule stands; the specific examples no longer do.)
- Never touch bare `localStorage` in tests — stub it via `vi.stubGlobal` like the existing tests do; `environment: 'jsdom'` does not provide a working bare global here. Production code reading it must guard for non-DOM runtimes.
- Any FE formatter for backend timestamps must detect zone info per value (date-only / naive / zoned), because patched and unpatched deployments coexist during a schema rollout.
- `bun update <pkg>` only truly updates DIRECT dependencies — passing a transitive name silently ADDS it to `package.json` at a major version outside every parent's range. Fix transitives by deleting their `bun.lock` lines and reinstalling; check `git diff package.json` afterwards. `bun why <pkg>` shows direct vs transitive first.
- bun does not support nested `overrides` and mis-resolves self-referential `npm:` aliases — do not attempt npm/pnpm override recipes here. TypeScript is held at ~6.0 because typescript-eslint needs the TS JS API that 7.0 does not ship. **Re-verified 2026-09-04 and still blocking:** with `typescript@7.0.2` installed, `tsc --noEmit` passes with zero errors, but `@typescript-eslint/parser` *throws at module load* (`typescript-eslint does not support TS 7.0`) because `dist/index.js` reads `ts.versionMajorMinor` and hard-throws on major >= 7 — so `lint`/`lint:strict` die, and that is a CI gate. The installed parser (**8.70.0**, re-verified 2026-09-15 — its `peerDependencies.typescript` and `typescript-estree`'s `SUPPORTED_TYPESCRIPT_VERSIONS` both still read `>=4.8.4 <6.1.0`) has not moved the boundary; upstream tracking is typescript-eslint#10940, and support is aimed at TS >=7.1, not 7.0. The official side-by-side escape hatch does not apply: parser + typescript-estree make 13 bare `require("typescript")` calls with no redirection hook, so pointing them at a TS 6 copy needs nested installs that bun cannot express in package.json. Do not retry the bump until #10940 closes. TS 6.0 hard-errors on `alwaysStrict` (TS5107), and browser code needs `ReturnType<typeof setTimeout>`, not `NodeJS.Timeout`.
- When deleting a backwards-compat aliasing layer, generate the rename map by PARSING the layer, then separately grep the test tree for its name as a `vi.mock` object KEY — call-site regexes never match those, and a stale service mock fails as a wrong-value assertion, not an import error. Diff alias name vs target name; some "aliases" are renames.
- The sidebar's ENTRIES are code-driven (`navigationRouteDefinitions` in `src/navigation/routeRegistry.tsx`), but who sees each entry and who may open each page come from its `route_access_policies` row (`nav_*` lists via `canAccessNavigationRoute`, `required_*`/`excluded_roles` via `ProtectedRoute`). *(Corrected 2026-10-20: this line used to say the rows drive only the RBAC admin panel.)* A file route that renders its page component directly instead of through `RouteById` skips the page check entirely — `/rates` and `/segments` opened by URL for anyone signed in until 2026-10-20; `navigation/routeGuardCoverage.test.ts` now fails on that.
- **An unmocked mount-time request can fail CI with every test green.** A component test that leaves a `useEffect` service call unmocked sends a real request to `http://localhost:3000/api/...`, which fails as a ky `NetworkError` up to ~0.9 s later (two full-jitter retries; measured ~0.8 s) — usually after its test, sometimes after vitest tore down jsdom, where any `setState` throws `ReferenceError: window is not defined` in React's `dispatchSetState`. Vitest reports an Unhandled Rejection and exits 1 with all tests passed; the PR run on identical code was green (master run 37104298910, `SettingsPage.tsx` booking-channels effect, 2026-10-03). Fix both sides: mock the service in the test, and guard `.then`/`.catch` setState with `let cancelled = false` + cleanup (precedent `UnifiedBookingModal.tsx:182`). Rerunning one file proves nothing — it almost never hits the race; count real calls with a wrapped `globalThis.fetch` instead (ky resolves it per request).

## 14. Infrastructure: a wedged unit makes the control run lie

`caddy validate` run as root pre-created the site's access log `root:root 0600`; the
`caddy` user could not open it, so `systemctl reload` HUNG for the full 90s timeout
instead of failing. Mid-diagnosis "the known-good config also hangs" looked like a
pre-existing defect — but the unit was still in `reload-notify` from the previous hung
attempt, and every later reload queued behind it.

- **A dependabot bump can pin a version that does not exist, and local gates never see it.**
  `dtolnay/rust-toolchain` tags are Rust versions; dependabot sorted them numerically and
  proposed `1.100.0`, which was never released (latest stable was 1.98.1). `cargo check`,
  clippy and the full suite all passed locally — the pin is CI-only, so nothing local could
  catch it, and three CI jobs died on `could not download nonexistent rust version`. This
  repo pins 1.95.0 in `rust-toolchain.toml` *and* both `Cargo.toml` `rust-version` fields, so
  an action pin that disagrees with those is wrong by construction. Before merging any action
  version bump, confirm the tag resolves to a real release.
- **A rolled-back host is a MIXED state — verify the running artefact, never the intent.**
  After `deploy.sh` rolled back, `/opt/saliminn/deploy.sh` was the NEW file (pins
  `postgres:19beta3`) while `/opt/saliminn/docker-compose.prod.yml` was the PREVIOUS
  release's (pins beta2). Compose wins for what actually runs, so a cutover step that said
  "expect beta3" silently brought a fresh volume up on beta2 and would have rebuilt the very
  incompatibility it was fixing. Read `SELECT version();` (or the equivalent) and branch on
  it. Related: `secrets.env` does not carry `IMAGE_TAG`, so a bare `docker compose` on that
  host aborts — `deploy.sh` exports it from `current-tag`.

**Rules:** before A/B testing a reload, assert the unit is `active/running` and settled,
or the control is contaminated — read `journalctl -u <unit>` for `Reloading → Reloaded`
pairs rather than trusting one timed invocation. Bound every production probe to a SINGLE
reload with an explicit `timeout` (chaining three in one SSH call overran the tool cap,
was SIGTERMed before its restore trap ran, and left the unit cycling). A reload that
hangs rather than errors means a permission the validator holds and the service does not.

- **A dismissed security alert carries a premise that can stop being true.** Dependabot #13 (glib `VariantStrIter` unsoundness) was dismissed 2026-09-04 as `not_used` — "we ship macOS + Windows" — and Linux deb/AppImage/rpm bundles started shipping 2026-09-19, so the dismissal reason went false with no alert. When a platform, target, or feature flag changes, re-read the dismissed alerts whose reasons name it (`gh api repos/<owner>/<repo>/dependabot/alerts?state=dismissed`).

## 15. This volume

- `Write`/`Edit` can fail transiently with `EACCES` on `/Volumes/APPLE EXTERNAL SSD /`; retry once before changing approach, then fall back to a Bash heredoc with quoted paths.
- After any flake (EACCES, "working directory was deleted"), re-verify recent edits by grepping an EXACT substring of the new content and confirming `git status` shows the file modified. A paraphrased grep false-alarmed once. (Files reverting to byte-exact HEAD is at least as well explained by a concurrent session — see theme 1 — so root cause here remains unverified.)
- `cargo` has reported `Fresh` while a source file's mtime was 14 minutes newer than the newest fingerprint; `cargo clean -p hotel-app-be` restored a truthful build.
- The Write tool requires an actual `Read` on an existing file in the same session before overwriting — having the content in context via a system reminder does not count.
- `git gc`/`prune` on this volume needs a clean `fsck` first; a past corruption ate 269 objects and was recovered via bare-clone pack copy.
