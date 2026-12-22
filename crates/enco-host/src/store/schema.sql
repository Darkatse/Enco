CREATE TABLE meta (
  key   TEXT PRIMARY KEY,
  value TEXT NOT NULL
) STRICT;
-- Keys: node_id = <ULID>, safe_mode = '0' | '1', and, once a command has founded or joined a
-- Space with the database, created_to = 'found' | 'join'; removed = '1' once the node knows that
-- it was removed from its Space

-- Consensus: this member's copy of the Raft log that orders the commands to the control plane.
CREATE TABLE consensus_log (
  log_index INTEGER PRIMARY KEY,
  term      INTEGER NOT NULL,
  leader    TEXT NOT NULL,               -- Serialized member that proposed the entry
  payload   TEXT NOT NULL                -- Serialized payload: blank, a command or a membership
) STRICT;

-- Consensus log: the vote this member last cast and the front of its log after purging.
CREATE TABLE consensus_log_state (
  singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
  vote      TEXT,                       -- Serialized vote; absent before the first
  purged    TEXT                        -- Position of the last entry removed from the log's front
) STRICT;
INSERT INTO consensus_log_state(singleton) VALUES (1);

-- Consensus state machine: the last applied entry and the Raft membership in force. Both
-- change only in the transaction that applies entries or installs a snapshot.
CREATE TABLE consensus_machine_state (
  singleton  INTEGER PRIMARY KEY CHECK (singleton = 1),
  applied    TEXT,                      -- Position of the last applied entry
  membership TEXT                       -- Serialized membership in force and the entry that set it
) STRICT;
INSERT INTO consensus_machine_state(singleton) VALUES (1);

-- Control plane: the version of everything the nodes of the Space share, written when the Space
-- is founded.
CREATE TABLE space (
  singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
  version   INTEGER NOT NULL
) STRICT;

-- Control plane: the nodes that are or were members of the Space, the first written when the
-- Space is founded. Configuration names a node by its name, which is unique among the members;
-- the Space's secrets are sealed with each member's sealing key. The other members dial a member
-- at its addresses and through the relays the members run, address its end of the connection by
-- its endpoint, and admit it by its identity key. A removed node keeps its row and gives up its
-- name.
CREATE TABLE members (
  node         TEXT PRIMARY KEY,
  name         TEXT NOT NULL,
  sealing_key  TEXT NOT NULL,
  identity_key TEXT NOT NULL,
  endpoint     TEXT NOT NULL,
  addresses    TEXT NOT NULL,            -- Serialized set of socket addresses; empty when no other member dials it directly
  relay        TEXT,                     -- Serialized relay URL and pinned certificate; absent when the node runs none
  votes        INTEGER NOT NULL CHECK (votes IN (0, 1)), -- Whether it votes on the order of commands
  removal      TEXT,                     -- Serialized Removal; absent while the node is a member
  CHECK (votes = 0 OR removal IS NULL)
) STRICT;

CREATE UNIQUE INDEX members_current_name ON members(name) WHERE removal IS NULL;

-- Control plane: the Space's secrets, each name's latest record. A removal keeps the row without
-- a value, so the name's version goes on counting and never repeats.
CREATE TABLE secrets (
  name       TEXT PRIMARY KEY,
  version    INTEGER NOT NULL CHECK (version > 0),
  ciphertext TEXT                        -- Sealed value; absent once removed
) STRICT;

-- Control plane: the members a secret's value is sealed to; none once it is removed.
CREATE TABLE secret_recipients (
  secret TEXT NOT NULL REFERENCES secrets(name),
  member TEXT NOT NULL REFERENCES members(node),
  PRIMARY KEY (secret, member)
) STRICT;

-- Node: the secrets set on this node alone, written by its secrets store and sealed to this node
-- only; they never enter the control plane. A removal keeps the row as for the Space's secrets.
CREATE TABLE local_secrets (
  name       TEXT PRIMARY KEY,
  version    INTEGER NOT NULL CHECK (version > 0),
  ciphertext TEXT                        -- Sealed value; absent once removed
) STRICT;

-- Node: the tickets this node issued, each by the hash of its secret; the secret itself is
-- never stored. A ticket lets the first node that uses it join; its lifetime bounds only that
-- first use.
CREATE TABLE tickets (
  secret_hash TEXT PRIMARY KEY,
  expires_at  TEXT NOT NULL,             -- Until when a node may use it for the first time
  used_by     TEXT                       -- The node that used it; absent until one has
) STRICT;

-- Control plane: how each command was decided. A command that arrives again changes nothing, and
-- its sender reads the first decision here.
CREATE TABLE decisions (
  command  TEXT PRIMARY KEY,
  decision TEXT NOT NULL                 -- Serialized Decision
) STRICT;

-- Control plane: the root directory, the authority over root names, which are unique in the
-- Space; a child's creation record is in its parent's Log.
CREATE TABLE root_directory (
  id               TEXT PRIMARY KEY,
  name             TEXT NOT NULL,
  created_at       TEXT NOT NULL,
  node             TEXT NOT NULL,
  profile          TEXT NOT NULL,
  working_dir_node TEXT NOT NULL,
  working_dir_path TEXT NOT NULL
) STRICT;

-- Control plane: the archives of roots. An archived root keeps its entry in the directory and
-- gives up its name.
CREATE TABLE root_archives (
  root TEXT PRIMARY KEY REFERENCES root_directory(id),
  at   TEXT NOT NULL
) STRICT;

-- Materialized: each row folds the Session's creation record, its archive and its own Log. A
-- root's row is written when this node follows the control plane, a child's in the transactions
-- that record its facts.
CREATE TABLE sessions (
  id            TEXT PRIMARY KEY,
  name          TEXT NOT NULL,
  created_at    TEXT NOT NULL,
  binding_node  TEXT NOT NULL,
  binding_epoch INTEGER NOT NULL,
  profile       TEXT NOT NULL,           -- Selected profile name
  working_dir_node TEXT NOT NULL,        -- Node owning the working directory
  working_dir_path TEXT NOT NULL,        -- Absolute UTF-8 working directory
  parent        TEXT REFERENCES sessions(id),
  archived_at   TEXT
) STRICT;

CREATE UNIQUE INDEX sessions_active_name ON sessions(name) WHERE archived_at IS NULL;

-- Node: the archives of children, each recorded by the node that holds the child's parent. A
-- Session is archived when it or an ancestor is recorded here or among the archives of roots.
CREATE TABLE child_archives (
  session_id TEXT PRIMARY KEY REFERENCES sessions(id),
  at         TEXT NOT NULL
) STRICT;

CREATE TABLE log (
  session_id TEXT NOT NULL REFERENCES sessions(id),
  epoch      INTEGER NOT NULL,
  seq        INTEGER NOT NULL,
  at         TEXT NOT NULL,
  body       TEXT NOT NULL,              -- Serialized EntryBody
  kind       TEXT GENERATED ALWAYS AS (json_extract(body, '$.kind')) VIRTUAL,
  event_id   TEXT GENERATED ALWAYS AS (CASE WHEN json_extract(body, '$.kind') = 'event_consumed' THEN json_extract(body, '$.event.id') END) VIRTUAL,
  plan       TEXT GENERATED ALWAYS AS (CASE WHEN json_extract(body, '$.kind') = 'attempt_started' THEN json_extract(body, '$.plan') END) VIRTUAL,
  PRIMARY KEY (session_id, epoch, seq),
  FOREIGN KEY (plan) REFERENCES context_plans(hash)
) STRICT;

CREATE UNIQUE INDEX log_event_id ON log(event_id) WHERE event_id IS NOT NULL;

CREATE TABLE tool_catalogs (
  hash TEXT PRIMARY KEY,
  body BLOB NOT NULL                     -- zstd-compressed frozen tool definitions
) STRICT;

CREATE TABLE context_plans (
  hash    TEXT PRIMARY KEY,              -- Complete ContextPlan identity, independent of encoding
  catalog TEXT NOT NULL REFERENCES tool_catalogs(hash),
  parent  TEXT REFERENCES context_plans(hash),
  body    BLOB NOT NULL                  -- zstd-compressed items, output budget and omissions
) STRICT;

CREATE TABLE evidence (
  hash TEXT PRIMARY KEY,                 -- Address of the uncompressed bytes
  body BLOB NOT NULL                     -- zstd-compressed mapping record or response it read
) STRICT;

CREATE TABLE inbox (
  order_no       INTEGER PRIMARY KEY AUTOINCREMENT,
  event_id       TEXT NOT NULL UNIQUE,
  session_id     TEXT NOT NULL REFERENCES sessions(id),
  event          TEXT NOT NULL           -- Serialized Event
) STRICT;
CREATE INDEX inbox_pending ON inbox(session_id, order_no);

CREATE TABLE schedules (
  id             TEXT PRIMARY KEY,
  session_id     TEXT NOT NULL REFERENCES sessions(id),
  rule           TEXT NOT NULL,
  message        TEXT NOT NULL,
  created_at     TEXT NOT NULL,
  state          TEXT NOT NULL CHECK (state IN ('active', 'done', 'cancelled')),
  last_due       TEXT,
  last_event_id  TEXT,
  CHECK ((last_due IS NULL) = (last_event_id IS NULL))
) STRICT;

CREATE TABLE connections (
  key   TEXT PRIMARY KEY,
  state TEXT NOT NULL
) STRICT;

CREATE TABLE connection_updates (
  connection TEXT NOT NULL REFERENCES connections(key),
  update_key TEXT NOT NULL,
  PRIMARY KEY (connection, update_key)
) STRICT;

-- One final outcome per logical delivery; the body contains no reply text.
CREATE TABLE deliveries (
  order_no   INTEGER PRIMARY KEY AUTOINCREMENT,
  connection TEXT NOT NULL REFERENCES connections(key),
  session_id TEXT NOT NULL,
  epoch      INTEGER NOT NULL,
  seq        INTEGER NOT NULL,
  body       TEXT NOT NULL,
  outcome    TEXT GENERATED ALWAYS AS (json_extract(body, '$.outcome.kind')) VIRTUAL,
  UNIQUE (connection, session_id, epoch, seq),
  FOREIGN KEY (session_id, epoch, seq) REFERENCES log(session_id, epoch, seq)
) STRICT;
CREATE INDEX delivery_failures ON deliveries(connection, order_no)
  WHERE outcome IN ('failed', 'unknown');

-- Control plane: what was registered, the same on every node. Identities derive from
-- registrations, so no table here counts anything.

-- A registration groups accepted content; each node's references may recover independently.
-- `node` is the member that offered it. `session` is the Session of the Agent that offered it,
-- which only the node that holds the Session has a row for, so the name it had then is recorded
-- beside it.
CREATE TABLE registrations (
  id           INTEGER PRIMARY KEY,
  node         TEXT NOT NULL,
  initiator    TEXT NOT NULL CHECK (initiator IN ('owner', 'host', 'agent')),
  session      TEXT,
  session_name TEXT,
  call         TEXT,
  reason       TEXT,
  created_at   TEXT NOT NULL,
  CHECK ((initiator = 'agent') = (session IS NOT NULL)),
  CHECK ((initiator = 'agent') = (session_name IS NOT NULL)),
  CHECK ((initiator = 'agent') = (call IS NOT NULL)),
  CHECK (initiator <> 'host' OR reason IS NULL),
  CHECK (initiator <> 'agent' OR reason IS NOT NULL)
) STRICT;

-- A name a registration wrote for a plugin, or its removal; the first one names the identity.
CREATE TABLE registration_names (
  registration INTEGER NOT NULL REFERENCES registrations(id),
  plugin_id    TEXT NOT NULL,
  name         TEXT,
  PRIMARY KEY (registration, plugin_id)
) STRICT;

-- Settings a registration brought for a plugin, identified by the two, and the code they run
-- with: bytes built from a source directory, the host's factory code, or for settings alone the
-- plugin's registered code, the bytes of its registered source directory or the host's factory
-- code it followed. Factory code names no bytes: each node runs its own host's. `sdk` is the SDK
-- a source directory was built with.
CREATE TABLE plugin_generations (
  registration INTEGER NOT NULL REFERENCES registrations(id),
  plugin_id    TEXT NOT NULL,
  settings     TEXT NOT NULL,
  origin       TEXT NOT NULL
               CHECK (origin IN ('directory', 'factory', 'settings', 'factory_settings')),
  artifact     TEXT,
  source       TEXT,
  sdk          TEXT,
  based_on     INTEGER,
  PRIMARY KEY (registration, plugin_id),
  FOREIGN KEY (based_on, plugin_id) REFERENCES plugin_generations(registration, plugin_id),
  CHECK ((origin IN ('directory', 'settings')) = (artifact IS NOT NULL)),
  CHECK ((origin = 'directory') = (source IS NOT NULL)),
  CHECK ((origin = 'directory') = (sdk IS NOT NULL)),
  CHECK ((origin = 'settings') = (based_on IS NOT NULL))
) STRICT;

-- The code a registration activated for a plugin: the generation it brought, or the host's
-- factory code run as itself, which names no bytes.
CREATE TABLE registration_code (
  registration INTEGER NOT NULL REFERENCES registrations(id),
  plugin_id    TEXT NOT NULL,
  factory      INTEGER NOT NULL CHECK (factory IN (0, 1)),
  generation   INTEGER GENERATED ALWAYS AS (CASE WHEN factory = 0 THEN registration END) VIRTUAL,
  PRIMARY KEY (registration, plugin_id),
  FOREIGN KEY (generation, plugin_id) REFERENCES plugin_generations(registration, plugin_id) DEFERRABLE INITIALLY DEFERRED
) STRICT;

-- A registered configuration document, identified by its registration.
CREATE TABLE config_generations (
  registration INTEGER PRIMARY KEY REFERENCES registrations(id),
  document     TEXT NOT NULL,
  source       TEXT NOT NULL
) STRICT;

-- The text a registration gave a file of standing instructions, or NULL where it removed the
-- file. `file` is the file's path in the home. Text is not built or tried, so no node keeps a
-- reference to it: what is registered is what the registrations a node followed left.
CREATE TABLE registration_instructions (
  registration INTEGER NOT NULL REFERENCES registrations(id),
  file         TEXT NOT NULL,
  text         TEXT,
  PRIMARY KEY (registration, file)
) STRICT;

-- Node: what runs here and how it fared; another node keeps its own.

-- Each follow of this node, by the registration it went through; none before the first. A
-- follow may pass several registrations at once. What the node runs reflects the registrations
-- through the latest row, and those after it wait to be followed.
CREATE TABLE followed (
  registration INTEGER PRIMARY KEY REFERENCES registrations(id)
) STRICT;

-- Each plugin's current and rollback references on this node. `_by` is the registration that
-- wrote a reference; `_factory` is the factory code it runs. A reference with only a
-- registration runs the bytes its generation names; factory code without a registration is what
-- recovery reached. With both, `registration_code` says whether it runs the generation's
-- settings or factory code as itself.
CREATE TABLE plugins (
  id                  TEXT PRIMARY KEY,
  named_by            INTEGER,
  active_by           INTEGER,
  active_factory      TEXT,
  active_generation   INTEGER GENERATED ALWAYS AS (CASE WHEN active_factory IS NULL THEN active_by END) VIRTUAL,
  rollback_by         INTEGER,
  rollback_factory    TEXT,
  rollback_generation INTEGER GENERATED ALWAYS AS (CASE WHEN rollback_factory IS NULL THEN rollback_by END) VIRTUAL,
  FOREIGN KEY (named_by, id) REFERENCES registration_names(registration, plugin_id),
  FOREIGN KEY (active_by, id) REFERENCES registration_code(registration, plugin_id),
  FOREIGN KEY (rollback_by, id) REFERENCES registration_code(registration, plugin_id),
  FOREIGN KEY (active_generation, id) REFERENCES plugin_generations(registration, plugin_id),
  FOREIGN KEY (rollback_generation, id) REFERENCES plugin_generations(registration, plugin_id)
) STRICT;

-- Each generation's trial, health or failure on this node, with the code it ran: the bytes its
-- registration named, or the factory code in `factory`.
CREATE TABLE generation_health (
  registration INTEGER NOT NULL,
  plugin_id    TEXT NOT NULL,
  factory      TEXT,
  status       TEXT NOT NULL CHECK (status IN ('trial', 'healthy', 'failed')),
  failure      TEXT,
  FOREIGN KEY (registration, plugin_id) REFERENCES plugin_generations(registration, plugin_id),
  CHECK ((status = 'failed') = (failure IS NOT NULL))
) STRICT;
CREATE UNIQUE INDEX generation_health_code
  ON generation_health(registration, plugin_id, ifnull(factory, ''));

-- The configuration that runs on this node.
CREATE TABLE config (
  singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
  active    INTEGER NOT NULL REFERENCES config_generations(registration)
) STRICT;

-- The name each follow replaced on this node, by the registration the follow went through,
-- read by the owner's rollback here; absent `previous` means the plugin had no name. A follow
-- moves a plugin's name when a registration it passed wrote one, and when one gave code to a
-- plugin that had none running here.
CREATE TABLE replaced_names (
  registration INTEGER NOT NULL REFERENCES followed(registration),
  plugin_id    TEXT NOT NULL,
  previous     INTEGER,
  PRIMARY KEY (registration, plugin_id),
  FOREIGN KEY (previous, plugin_id) REFERENCES registration_names(registration, plugin_id)
) STRICT;

-- The configuration a follow replaced on this node when it activated another, by the
-- registration the follow went through.
CREATE TABLE replaced_config (
  registration INTEGER PRIMARY KEY REFERENCES followed(registration),
  previous     INTEGER NOT NULL REFERENCES config_generations(registration)
) STRICT;

-- Node: the registrations of this node's own intent, which the node counts and commits by itself;
-- the control plane holds none of them. `followed` is the latest registration of the Space's
-- intent the node had followed when it committed the row: with `number`, it orders the
-- registrations of both scopes as this node committed them.
CREATE TABLE node_registrations (
  number       INTEGER PRIMARY KEY,
  initiator    TEXT NOT NULL CHECK (initiator IN ('owner', 'host', 'agent')),
  session      TEXT,
  session_name TEXT,
  call         TEXT,
  reason       TEXT,
  followed     INTEGER REFERENCES registrations(id),
  created_at   TEXT NOT NULL,
  CHECK ((initiator = 'agent') = (session IS NOT NULL)),
  CHECK ((initiator = 'agent') = (session_name IS NOT NULL)),
  CHECK ((initiator = 'agent') = (call IS NOT NULL)),
  CHECK (initiator <> 'host' OR reason IS NULL),
  CHECK (initiator <> 'agent' OR reason IS NOT NULL)
) STRICT;

-- What a registration that changed `node/config.toml` left of it: the document with the address
-- of the exact file, or neither where it removed the file.
CREATE TABLE node_configurations (
  registration INTEGER PRIMARY KEY REFERENCES node_registrations(number),
  document     TEXT,
  source       TEXT,
  CHECK ((document IS NULL) = (source IS NULL))
) STRICT;

-- The text a registration that changed `node/AGENTS.md` gave it, or NULL where it removed the
-- file.
CREATE TABLE node_instructions (
  registration INTEGER PRIMARY KEY REFERENCES node_registrations(number),
  text         TEXT
) STRICT;

-- Reuse is a build policy, not a promise of bit-identical recompilation.
CREATE TABLE builds (
  source     TEXT NOT NULL,
  sdk        TEXT NOT NULL,
  artifact   TEXT NOT NULL,
  toolchain  TEXT NOT NULL,
  created_at TEXT NOT NULL,
  PRIMARY KEY (source, sdk)
) STRICT;

-- The navigation manual of a plugin source, rendered from rustdoc when the source was built.
CREATE TABLE manuals (
  source TEXT PRIMARY KEY,
  manual TEXT NOT NULL
) STRICT;

-- Node: what this node's home last took from or gave to the Space's registrations, one row per
-- Space unit present in the baseline; `plugin_id` is set only for `plugins/<name>` rows so a
-- directory without local drafts moves with a rename registered elsewhere.
CREATE TABLE home_baselines (
  path      TEXT PRIMARY KEY,
  content   TEXT NOT NULL,
  plugin_id TEXT
) STRICT;
