---
name: agent-role
description: Set or update this agent's own role with the update_role tool so its description and responsibilities persist across turns. Use when you are told what you are for, when you spawn sub-agents, or when you need to record or revise your responsibilities.
metadata:
  short-description: Update your own agent role
---

# Define Your Agent Role

An **agent role** is a durable fact stored on your thread: a one-line
`description` of what you are for, plus `instructions` — the base instructions
that shape how you work. It survives turns, compaction and resume, and the
description is what other agents see when they list agents.

## How to set it

Call the `update_role` tool with two arguments:

- `description` — one short sentence describing this agent's job. Keep it
  concrete: it is shown in agent lists so other agents can tell what you are
  for.
- `instructions` — the standing base instructions for this agent. State
  what the agent is for and how it should behave. Keep it focused; this is not
  a place for task-specific notes.

The role is written to this thread's durable state immediately. Its
`instructions` become the thread's base instructions only after the **next
successful compaction**, so the current request keeps its existing base
instructions and prefix cache until then. No restart is needed, and nothing is
written to `$MORPHEUS_HOME/agents` or any file on disk.

## When to update

- When you are told your role or responsibilities.
- When you take on a durable duty that should outlive the current task.
- When your duties change; call `update_role` again with the new description
  and instructions. Each call replaces both.

## What to avoid

- Do not create or edit role files; roles are not files any more.
- Do not put task-specific notes in the role — those belong in the
  conversation or project memory.
- If you were told your path in the agent tree (for example `/owner/child`),
  keep using it in your task reports; it is owned by the client, not the role.
