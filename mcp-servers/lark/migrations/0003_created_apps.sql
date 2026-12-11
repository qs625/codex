-- Support for creating a brand-new Feishu/Lark app from the MCP itself.
--
-- `lark_auth_login` on an unbound thread runs `lark-cli config init --new` in a
-- supervised child process. That in-flight creation is the same "pending,
-- keyed by thread, expires in ~10 minutes" state as a device-flow login, so it
-- lives in `pending_auth` with a `mode` discriminator plus the extra facts
-- needed to supervise the child and reap it across restarts.
--
-- `mode = 'device'` rows keep the original semantics and leave the new columns
-- null. `mode = 'create'` rows carry the child process-group id and the unique
-- profile name to look for once the child exits.
ALTER TABLE pending_auth ADD COLUMN mode TEXT NOT NULL DEFAULT 'device';
ALTER TABLE pending_auth ADD COLUMN pid INTEGER;
ALTER TABLE pending_auth ADD COLUMN profile_name TEXT;

-- A created app is appended to the user's real `~/.lark-cli` config as a named
-- profile (`config init --new --name <unique>`), so many bots can coexist. Every
-- later `lark-cli` call for that app (send/reply/consume) targets it with
-- `--profile <name>`, so the binding records the profile name. Apps bound from
-- an existing profile may leave it null (they use the app id as the profile).
ALTER TABLE thread_bindings ADD COLUMN profile_name TEXT;
