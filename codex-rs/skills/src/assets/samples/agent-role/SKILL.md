---
name: agent-role
description: Set or update this agent's own role with the update_role tool. Use when you are given a standing way of working, are told what you are for, or take on responsibilities that outlast the current task.
metadata:
  short-description: Update your own agent role
---

# Define Your Agent Role

Use `update_role` when you are given a standing way of working rather than a
one-off task: for example, when you are told what you are for, assigned an
ongoing duty, or asked to act with a specific set of responsibilities. The
role has a one-line `description` of what you are for and `instructions` that
shape how you work.

## How to set it

Call the `update_role` tool with two arguments:

- `description` — one short sentence describing this agent's job. Keep it
  concrete: other agents see it when they ask about you.
- `instructions` — the standing instructions for this agent. State what you
  are for and how you should behave. Keep it focused; this is not a place for
  task-specific notes.

## When to update

- When you are told your role or responsibilities.
- When you take on an ongoing duty that should outlive the current task.
- When your duties change; call `update_role` again with the new description
  and instructions. Each call replaces both.

## What to avoid

- Do not put task-specific notes in the role — those belong in the
  conversation or project memory.
- Do not use `update_role` to change what you are doing for a single request;
  use it only for standing responsibilities.
- If you were told your path in the agent tree (for example `/owner/child`),
  keep using it in your task reports; it is separate from the role.
