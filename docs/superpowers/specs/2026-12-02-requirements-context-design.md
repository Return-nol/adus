# Requirements context for the Verifier (PRD, user story, acceptance criteria)

Date: 2026-12-02 · Status: implemented · Size: project

## Implementation deviations

The code follows this design except for the points below. Where a section differs, the code and [SPEC.md](../../SPEC.md) (§§3.1, 5, 8.4) are right.

- Azure work-items batch calls use `errorPolicy=omit` and skip omitted (missing) items. A 401/403 on a work-items batch (Azure), or a GitHub GraphQL call with no usable data, makes `pr_requirements` return `Err`; the stage turns it into one `warn` naming the likely missing PAT scope (Azure Work Items Read, GitHub Issues read), runs the review without requirements and never marks the connection unauthorized.
- GitHub partial GraphQL data skips only the unreadable issues or parents (one `warn` naming the likely missing scope when an error is `FORBIDDEN`); the call is retried once without `parent` on older GHES.
- GitHub PRD version exception: a file in the PR's own repo that the PR changes is read at the PR head, even though a blob link always names a ref (rule 1 would otherwise always win).
- An issue with an empty body uses its title alone. Any parent counts as a story, regardless of its type; Azure also treats `Requirement` as a story type.
- The linked-items block is sized first; story briefs share the rest of the 8,000 chars, with forward carry of unused share.
- `quote_found` checks any fetched requirement text (`full`) only, not the brief (its source labels are model-written), after trimming surrounding quotation marks (`"`, `“`, `”`, `'`) and whitespace from the quote. A `requirement_quote` that is not a string, or that a truncated reply cut off (only a bare `"keep": false` could be read), counts as unfound, so the finding is kept. A quote that is not found is a `warn`. `search_requirements` ranks sections by case-insensitive substring hits (terms under 3 chars ignored).
- The brief fallback (not cached) applies when the call fails or no quote survives the verbatim check.
- The requirements stage starts before the clone, is bounded by the Finder deadline, and a late result is ignored.
- `VerifyInput` gains `requirements_toolbox`; security candidates never get `<requirements>` or the search tool.
- The Verifier carve-out sentence now reads "This rule and the one above never remove a finding about a security hole, lost or corrupted data, or a crash."
- `CACHE_BREAK` (U+001E) splits a user prompt into an Anthropic-cached prefix and the rest, is stripped from wire text and traces (every U+001E in a prompt), and is placed after `<requirements>` (or after `<pr_manifest>`).
- PRD links are never requested directly: every request is rebuilt on the configured base URL, and the host, organization and owner rules apply as in SPEC §5.

## Intent

Peers reported that Adus posts findings about behaviour that the PRD specifies on purpose ("by design" per the PRD). The review lacks the business context: today the only intent Adus sees is the PR description. It is cut to 500 chars for tool-enabled Finder runs and 4,000 for the Verifier, and the Verifier is told never to drop a finding on the description alone, because the PR author wrote it.

The team already links that context to every PR:

- **Azure DevOps:** PR → linked work item → parent User Story (Description + Acceptance Criteria) → link in the story description to a PRD file in a repository of the same organization.
- **GitHub:** PR → linked issue → parent issue (body with the story and acceptance criteria) → link to a PRD file in a repository of the same owner.

Adus fetches that context itself and gives the Verifier a compact, cached brief plus an on-demand search over the full text. Findings that the requirements explicitly describe as wanted behaviour can then be dropped, while security, data-loss and crash findings never are.

## Goals

- Fewer false positives on behaviour the requirements state as intended.
- Works for both providers (settings apply to every repository).
- Token cost stays bounded as PRDs grow:
  - the full PRD never enters a prompt whole;
  - unchanged requirements are never summarized twice.
- Context is fetched deterministically (always present when linked), and the Verifier can also query it on demand.
- Reviews never fail or slow past their deadlines because of this feature.

## Non-goals

- **Figma.** It is phase 2, pending the peers' false-positive examples (UI vs logic). The `RequirementDoc` shape below is the extension point.
- An "acceptance criteria not met" lens or a new finding category.
- Requirements for the Finder, Sharded Rules, Dedup, Severity, Enricher, thread replies, push validation or the PR-close curator.
- A dashboard view of the fetched requirements, and a doctor check for the new PAT scope.
- MCP. Adus is the only consumer and every source is reachable with the existing PAT. The analysis is kept below under Approaches.
- Azure Wiki pages, non-text PRDs (PDF, DOCX), Jira, Confluence, Notion.
- Requirements from issues that are only mentioned (`#12`) without a closing keyword or a manual link on GitHub.

## Anti-goals

- A requirement text that hides a real security, data-loss or crash finding.
- Following a link to a host outside the PR's own organization or owner. That would be SSRF, and the PAT could leak to that host.
- Requirements text acting as instructions: it is untrusted data, like every other prompt section.
- A review that fails, retries or posts nothing because a work item, issue or PRD could not be read.

## Approaches

Two decisions were taken separately: how Adus gets the data (native API or MCP), and who decides when context is read (Adus up front, or the model through a tool).

- **A. Native fetch up front, brief in the Verifier prompt, plus a native search tool (chosen).**
  - Deterministic: the brief is present whenever requirements are linked.
  - Cached by content hash, and uses the same PAT.
  - The search tool gives the "query when needed" behaviour without a new service.
  - Cost: one fast-model call per new or changed set of requirements.
- **B. On-demand tool only.**
  - Cheaper when the context is rarely needed.
  - But the model must know it needs to ask, and the false positives come precisely from the model not knowing the behaviour is intended.
  - Diff-only runs have no tools.
  - Rejected as the only mechanism; kept as the search tool inside A.
- **C. Separate MCP server, with Adus as an MCP client.** Not now; see the decision record below for the reasons and the triggers to revisit.

## Decision record: no MCP for now

**Decision.** Requirements are fetched by Adus's own provider clients (Azure DevOps REST and GitHub GraphQL/REST) with the PAT it already holds. On-demand querying is a native Verifier tool (`search_requirements`). Adus does not run, or connect to, an MCP server for this feature.

**Context.** A peer proposed a custom MCP server so the review agent could "query context as needed". Three facts shape the choice:

- Every source today lives in the PR's own Azure organization or GitHub owner:
  - work items or issues, linked from the PR;
  - stories, which are their parents;
  - PRD files in repositories of that organization or owner.
- Adus is the only consumer. No other agent (Claude Code, an IDE, another bot) needs this context.
- The problem is false positives on intended behaviour. They happen because the model does not know the behaviour is intended, so it also would not know to ask.

**Two separate questions.**

- *Protocol:* native API calls or MCP. MCP is a transport for tools that someone else built.
- *Retrieval mode:* up front, decided by Adus, or on demand, decided by the model.

MCP does not imply on-demand, and on-demand does not need MCP: Adus already runs native on-demand tools (`read_file`, `grep`, `find_symbol`) in its own agent loop.

**Why not MCP now:**

1. **No capability gained.** All sources are reachable with the existing PAT through APIs Adus already calls. An MCP server would wrap the same calls.
2. **More moving parts:**
   - Adus has no MCP client today.
   - An MCP server is one more service to deploy, monitor and upgrade.
   - The PAT would sit in two places.
   - Every tool call adds a network hop inside the review deadlines.
3. **Weaker fit to the problem.** A model-driven query tool only helps when the model suspects intent, and diff-only runs have no tools at all. The fixed brief covers the cases the model would not ask about. The native search tool still covers deeper questions.
4. **Security surface.** Each tool result is another untrusted input channel, and link following must stay restricted to the PR's own organization or owner. Both are easier to enforce in one codebase.

**When to adopt MCP (any of these):**

- **Non-provider sources.** Requirements or designs live outside Azure DevOps and GitHub (Figma, Confluence, Jira, Notion, Google Drive), and that system offers an MCP server suited to a headless server: remote transport, non-interactive token auth, read-only tools. One such source alone is cheaper as a small native REST integration. Two or more justify a generic MCP client.
- **Other consumers.** Other agents (developers' Claude Code, IDE assistants, other bots) need the same context. A shared MCP server then avoids each tool re-implementing the integration, and Adus can consume it too.
- **Open search.** The need becomes searching a large knowledge base that is not linked to the PR (old PRDs, ADRs, wikis), and a search service already exposes it.
- **Retrieval owned outside Adus.** Another team should own and change the retrieval logic without changing Adus code.

**How a later switch stays cheap.** Every source produces `RequirementDoc` values consumed by `requirements.rs`. The brief, its cache, the search tool and the Verifier rules depend only on those values. Adopting MCP later means adding one source. Most likely that is a generic MCP-client plugin under the plugin system from PR #13, with a per-server allowlist of read-only tools, call timeouts inside `deadlines.finder`, results passed through `redact_secrets` and treated as untrusted data, and Adus still calling the tools itself up front. Nothing downstream changes.

**Figma specifically.**

- Its value depends on the false-positive examples: it matters for UI behaviour, much less for logic or APIs.
- Figma's official MCP server targets IDE coding agents (desktop app, or remote with per-user OAuth) and returns code-generation context, which costs many tokens. That fits a headless bot poorly.
- If Figma is needed, phase 2 starts with Figma REST (a token, plus the `node-id` from the PR link), pulling only text layers, Dev Mode annotations and component names as one more `RequirementDoc` source.

## Design

### 1. Provider fetch: `GitProvider::pr_requirements`

A new trait method with a default implementation, so fakes and future providers keep compiling:

```rust
async fn pr_requirements(&self, repo: &RepoRef, pr: &PullRequest, changed_paths: &[String]) -> Result<RequirementSet, GitError> { Ok(RequirementSet::default()) }

#[derive(Default)]
pub struct RequirementSet {
    pub linked: Vec<RequirementDoc>,      // the PR's linked work items / issues that are not stories
    pub stories: Vec<RequirementStory>,   // at most 3
}

pub struct RequirementStory {
    pub key: String,                      // provider id of the story / parent issue (e.g. "azure:1234", "github:org/repo#56")
    pub doc: RequirementDoc,              // title + description + acceptance criteria
    pub files: Vec<RequirementDoc>,       // PRD files linked from the story, at most 3
}

pub struct RequirementDoc {
    pub kind: RequirementKind,   // WorkItem | Issue | File
    pub title: String,           // work item / issue title, or file path
    pub url: Option<String>,     // web link for citations
    pub text: String,            // plain text (HTML stripped)
}
```

A linked item that is itself a story (User Story / Product Backlog Item, or a GitHub issue without a parent) goes into `stories`, not `linked`.

**Azure:**

1. `GET …/pullRequests/{n}/workitems` returns the linked work item ids.
2. `GET {org}/_apis/wit/workitems?ids=…&$expand=relations` returns the type, title, `System.Description` and `Microsoft.VSTS.Common.AcceptanceCriteria`, plus relations.
3. For each linked item that is not a User Story or Product Backlog Item, follow its `System.LinkTypes.Hierarchy-Reverse` parent, one level. Collect up to 3 distinct stories. The linked items' own title and description are kept as well.
4. Convert the HTML to plain text.
5. In each story's text, find links to files in `_git/{repo}?path=…`:
   - only on `dev.azure.com/{org}` or `{org}.visualstudio.com`, where `{org}` is the connection's own organization;
   - at most 3 per story;
   - fetched with the Items API (`includeContent`), at the version chosen by the **PRD version rule** below.

**GitHub:**

1. GraphQL `pullRequest.closingIssuesReferences` (first 10) returns the linked issues with title, body and URL.
2. Each issue's `parent` (sub-issues) gives the parent issue, one level, up to 3 distinct parents. When the field is unsupported (older GHES), parents are skipped.
3. In the parent bodies (and the linked issue bodies when there is no parent), find links of the form `https://{host}/{owner}/{repo}/blob/{ref}/{path}`:
   - `{host}` is the connection's host, and `{owner}` is the PR repository's owner;
   - at most 3 per issue;
   - fetched with the contents API, at the version chosen by the **PRD version rule** below.

**PRD version rule (both providers):**

1. The link names a version (Azure `version=GB…`/`GC…`, GitHub `blob/{ref}`): use it.
2. Otherwise, when the file lives in the PR's own repository and the PR changes it (its path is in the PR diff): use the PR head (`head_sha`). The PR's version of the PRD is the one this change follows.
3. Otherwise: the repository's default branch.

**Trust (decided).** PRDs and stories are written and changed by the product team, so every fetched source is trusted as a statement of intended behaviour, including a PRD at the PR's head or branch and work items or issues edited by anyone. There is no author filtering. The only guard is the Verifier carve-out: never drop a security, data-loss or crash finding. Accepted residual risk: a PR author could write "intended" text into a PRD or story to excuse another kind of bug, and on a public GitHub repository anyone could open an issue and link it from a fork PR. Revisit (filter by ref, path or author) if that is ever seen.

**Both providers:**

- **Limits:**
  - at most 10 linked items;
  - at most 3 stories or parent issues;
  - at most 3 files per story;
  - each file cut at 200,000 chars with a `[truncated]` marker.
- **Skips:** a file that is not valid UTF-8 text is skipped, with a debug log.
- **Duplicates:** the same file linked twice is fetched once.
- **Errors:** a 401, 403 or 404 on any step skips that item. It is logged at `warn` once per review, naming the missing PAT scope when it is a 401 or 403 (Azure: Work Items Read; GitHub: Issues read). It never fails the review.

### 2. Requirements stage (`crates/review/src/requirements.rs`)

The stage starts concurrently with clone and Finder, and is bounded by `deadlines.finder`. Its result is awaited right before the Verifier starts. When it is not done or fails, the Verifier runs without requirements, as it does today.

The stage is skipped entirely (no API call) when `settings.requirements_context` is false or the PR has no changed files.

Steps:

1. **Fetch:** `pr_requirements`, then `redact_secrets` on every text.
2. **Normalize each story group:** the story text (with acceptance criteria), then its files. Normalization means HTML to text, line endings unified, and runs of whitespace collapsed. Each group's input is capped at 200,000 chars, cutting files before the story text.
3. **Cache per story group (my call).**
   - The key is the SHA-256 of `BRIEF_PROMPT_VERSION` plus the group's normalized input.
   - A cached brief is used with no LLM call.
   - Rationale: each PR usually links a different task under the same story. Caching the whole link set would almost never hit; caching per story means another PR of the same story, or another push of the same PR, reuses the brief.
   - Linked non-story items (`linked`) are never briefed. Their text is appended raw to the brief, each capped at 2,000 chars.
4. **Build a group's brief:** one single-turn call per uncached group, through `agent::chat_single_turn`.
   - `call = "requirements_brief"`, on the fast model at `ReasoningEffort::Low`, with at most 4,096 output tokens.
   - The answer is structured: `{"quotes": [{"text": "<verbatim sentence or passage>", "source": "<doc title> › <section heading>"}]}`. It holds sentences that state intended behaviour, business rules, constraints and accepted limitations, with no paraphrase.
   - **Verbatim check in code (my call):** a quote is kept only when its normalized text is a substring of the group's normalized input. Others are dropped and counted in the trace. This stops the brief from inventing "by design" text.
   - The kept quotes are stored, rendered as `- "<text>" (<source>)` lines.
   - When the call fails, returns nothing usable, or keeps no quote, the group's brief is the first part of its normalized story text (story and acceptance criteria). That fallback is not cached.
5. **Assemble:** the stories' briefs in link order, then the raw `linked` texts. The total is capped at 8,000 chars, split evenly across groups (a group's unused share goes to the next).
6. **Output:** `Requirements { brief: String, full: Vec<RequirementDoc> }`. `full` holds every fetched doc (linked, stories and files) and stays in memory for the search tool for the rest of the review.

**`requirement_briefs` table (migration 0012, my call):**

- Columns: `connection_id` (FK → `connections`, `ON DELETE CASCADE`), `content_sha256`, `brief`, `model`, `created_at`.
- Primary key: `(connection_id, content_sha256)`.
- Scoping by connection: deleting a connection removes the business text taken from its PRDs, and repositories of the same connection (for example a frontend and a backend repo under one story) still share briefs.
- No TTL. One row exists per distinct content version, so growth is small.

### 3. Verifier

- **Prompt section:** a `<requirements>` section holds the brief. It sits right after `<pr_manifest>`, before the per-file `<rules>` and the per-candidate sections (`<diff>`, `<code_context>`, `<candidate>`), so every candidate in a review shares it as a cacheable prefix. On Anthropic, add one `cache_control` breakpoint at the end of the PR-wide part of the user message, so concurrent first turns hit the cache.
- **Omitted for security findings:** candidates with `category = security` get neither the section nor the tool, because the safety carve-out means requirements can never drop them.
- **Search tool:** `search_requirements(query)` is offered with the other read-only Verifier tools when a checkout exists and the requirements are non-empty.
  - It searches `full` locally, with no LLM call.
  - Each doc is split into sections at markdown headings, or at blank-line paragraphs when there are no headings.
  - Sections are ranked by query-term hits, case-insensitive.
  - It returns the top 5 sections, each with its doc title and heading, at most 4,000 chars in total.
  - Diff-only Verifier runs get the brief only.
- **Drop rule:** the existing "someone maintaining the repository wrote down that the flagged behaviour is wanted" rule gains `<requirements>` as a source:
  - The requirement must state, in words the Verifier quotes in its `rationale`, that the flagged behaviour is wanted, and the finding must describe no harm beyond what that text accepts.
  - The existing carve-out still applies: never drop a security hole, lost or corrupted data, or a crash.
  - `<requirements>` joins the untrusted-data list.
- **Quote check in code (my call):**
  - `submit_verdict` (and the JSON-answer form) gains an optional `requirement_quote` field. The Verifier must fill it when it drops a finding because a requirement says the behaviour is wanted.
  - With `keep = false` and a `requirement_quote` whose normalized text is not a substring of the brief or of any fetched requirement text (`full`), the finding is **kept**. This is logged in the trace as `requirement quote not found`.
  - A drop without the field is judged as today.
- **Unchanged:** `<pr_description>` is still never enough on its own.

### 4. Settings

- **Migration 0012:** `settings.requirements_context boolean NOT NULL DEFAULT true`.
- **API:** exposed in the existing settings API (its existing GET and update method).
- **Dashboard:** a switch on the Settings page ("Use linked work items / issues and PRDs as review context").

### 5. Docs

- **SPEC.md:**
  - Git provider methods and PAT scopes;
  - pipeline stage, deadlines, Verifier prompt and rules;
  - the `requirement_briefs` table and setting;
  - security rules for following links;
  - the §10 entry.
- **ARCHITECTURE.md:** the new concurrent stage and the Verifier input.
- **AGENTS.md:** add `requirements_brief` to the traced call labels.

## Constraints

- Clean-room and no-assumption rule (AGENTS.md) applies.
- Every LLM call goes through `agent::chat_single_turn` with its `call` label (traced). Every text passes `redact_secrets` before a prompt or a log.
- The Finder's `<ReviewInstructions>` are untouched and stay byte-identical across specialists.
- `dyn Trait` stays at the existing seams. `pr_requirements` is a method on `GitProvider`, not a new seam.
- Runtime `sqlx::query` with `FromRow` (no macros). DB tests use `#[sqlx::test(migrations = "../../migrations")]`.
- API errors use `ApiError`, with the `ApiJson`, `ApiPath` and `ApiQuery` extractors.
- `web/` follows `web/AGENTS.md` and DESIGN.md (`#lib/...`, skeletons).
- The timeout hierarchy and its compile-time asserts are unchanged. The stage lives inside `deadlines.finder`.
- PAT never appears in logs, errors or prompts. Links are fetched through the provider API with the PAT, never by a raw GET of the URL.

## Left to the builder

- HTML-to-text conversion (a small existing dependency or a minimal tag stripper; no new heavy dependency).
- The exact brief prompt and search ranking, within the rules above.
- The exact GraphQL queries, and how the GHES absence of `parent` is detected.
- The test split, which must cover at least:
  - wiremock for both providers' chains and the PRD version rule;
  - link filtering: a foreign host, organization or owner is ignored;
  - a cache hit makes no LLM call;
  - a non-verbatim brief quote is dropped;
  - the Verifier prompt includes `<requirements>` for a bug candidate and omits it for a security candidate;
  - a drop whose `requirement_quote` is not found keeps the finding;
  - search returns ranked, capped sections.
