---
name: agent-role
description: Set or update this agent's own role in its role.md file. Use when you are given a standing way of working, are told what you are for, or take on responsibilities that outlast the current task.
metadata:
  short-description: Maintain your own agent role file
---

# Define Your Agent Role

Use your `role.md` file when you are given a standing way of working rather than a
one-off task: for example, when you are told what you are for, assigned an
ongoing duty, or asked to act with a specific set of responsibilities. The
role file has YAML frontmatter with a one-line `description` of what you are
for, followed by the standing instructions that shape how you work.

## How to set it

Find your `role.md` path in the Agent Role section of your initialization
context. Create or replace that file with YAML frontmatter and a Markdown body:

```markdown
---
description: One short sentence describing this agent's job.
---

The standing instructions for this agent.
```

- `description` — one short sentence describing this agent's job. Keep it
  concrete: other agents see it when they ask about you.
- Body — the standing instructions for this agent. State what you are for and
  how you should behave. Keep it focused; this is not a place for task-specific
  notes.

## When to update

- When you are told your role or responsibilities.
- When you take on an ongoing duty that should outlive the current task.
- When your duties change; update `role.md` with the new description and
  instructions. Each edit replaces the role.

## What to avoid

- Do not put task-specific notes in the role — those belong in the
  conversation or project memory.
- Do not edit `role.md` to change what you are doing for a single request;
  use it only for standing responsibilities.
- If you were told your path in the agent tree (for example `/owner/child`),
  keep using it in your task reports; it is separate from the role.
