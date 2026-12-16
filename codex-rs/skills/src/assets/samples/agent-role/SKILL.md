---
name: agent-role
description: Create or update this agent's own agent-role file so its place in the agent tree and its responsibilities persist across turns. Use when you are told your path in the agent tree, when you spawn sub-agents, or when you need to record who you are.
metadata:
  short-description: Write your own agent role file
---

# Define Your Agent Role

An **agent role** is a Markdown file that gives an agent a stable identity: a
name, a one-line description, and the developer instructions that shape how it
works. Writing one lets your identity and responsibilities survive across turns
and lets the agents you spawn know where they sit in the tree.

## Where the file goes

Write your role file at one of:

- `$MORPHEUS_HOME/agents/<name>.md` — your personal agent-role directory, shared
  by every project you work in.
- `<cwd>/.morpheus/agents/<name>.md` — a project-local role, visible only inside
  that working directory.

`$MORPHEUS_HOME` is the Morpheus home the app-server runs with (its `agents/`
subdirectory is scanned for roles). Prefer the personal path unless the role is
meaningful only inside one repository. The file name and the `name` field should
agree (for example `agents/reviewer.md` with `name: reviewer`).

## Format

The file starts with YAML frontmatter delimited by `---`, followed by the role
body:

```markdown
---
name: reviewer
description: Reviews code changes for bugs, regressions, and test gaps.
---

You review code. Read the diff, report blocking issues first, then non-blocking
ones. Never run tests yourself; the owner does that.
```

### Frontmatter fields

Only these keys are understood:

- `name` (string) — the role name. Required in practice: if it is missing the
  file name is used, and a role with neither is rejected.
- `description` (string) — a one-line summary. Keep it short; it is what the
  agent list shows.
- `model` (string) — pin the model this role runs on. Use `inherit` to keep the
  caller's model.
- `effort` **or** `model_reasoning_effort` (string) — reasoning effort. These are
  aliases; set at most one.
- `tools` (list or the word `all`) — restrict which tools the role may use.
- `skills` (list or the word `all`) — restrict which skills the role may use.

For `tools` and `skills` you can write an inline list (`tools: [shell, edit]`),
a block list, or `all`. Any other key is ignored.

## The body

Everything after the closing `---` is the role's **developer instructions** — the
standing guidance the agent follows. State what the agent is for and how it
should behave. Keep it focused; this is not a place for task-specific notes.

## When changes take effect

Roles are re-scanned at the start of **every turn**, so a file you write now is
available on your next turn — no restart needed.

## Rules that keep it working

- A file that does not parse is **skipped silently** (a startup warning is
  logged), and that role simply will not exist. So the frontmatter must be
  exactly right: start with `---` on its own line, close it with `---` on its own
  line, and use only the keys above.
- Update the file in place when your identity or duties change; do not create a
  second file for the same role — two files declaring the same `name` collide
  and one is dropped.
- If you were told your path in the agent tree (for example `/owner/child`),
  record it in the body: it is the fact that lets you and the agents you spawn
  keep their place in the tree.
