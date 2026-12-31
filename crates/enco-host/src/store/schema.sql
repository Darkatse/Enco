CREATE TABLE meta (
  key   TEXT PRIMARY KEY,
  value TEXT NOT NULL
) STRICT;
-- Keys: node_id = <ULID>, safe_mode = '0' | '1', and, once a command has founded or joined a
-- Space with the database, created_to = 'found' | 'join_as_full_node' | 'join_as_witness';
-- removed = '1' once the node knows that it was removed from its Space; declared_uptime = a
-- serialized DeclaredUptime, which the node declared last: undecided until `decisions` has its command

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
  sealing_key  TEXT,                     -- What the Space's secrets are sealed with for a full node; absent for a witness
  uptime       TEXT,                     -- Serialized Uptime of a full node; absent for a witness
  identity_key TEXT NOT NULL,
  endpoint     TEXT NOT NULL,
  addresses    TEXT NOT NULL,            -- Serialized set of socket addresses; empty when no other member dials it directly
  relay        TEXT,                     -- Serialized relay URL and pinned certificate; absent when the node runs none
  votes        INTEGER NOT NULL CHECK (votes IN (0, 1)), -- Whether it votes on the order of commands
  removal      TEXT,                     -- Serialized Removal; absent while the node is a member
  CHECK ((sealing_key IS NULL) = (uptime IS NULL)),
  CHECK (votes = 0 OR removal IS NULL)
) STRICT;

CREATE UNIQUE INDEX members_current_name ON members(name) WHERE removal IS NULL;

-- Control plane: every time a node was out of contact with the rest of the Space. An absence that
-- has ended keeps its row; that of a removed node never ends.
CREATE TABLE absences (
  node    TEXT NOT NULL REFERENCES members(node),
  number  INTEGER NOT NULL CHECK (number > 0), -- Which of the node's absences it is, without a gap
  since   TEXT NOT NULL,                 -- Since when nothing was heard from the node
  back_at TEXT,                          -- When the node was back; absent while it is not
  PRIMARY KEY (node, number)
) STRICT;

CREATE UNIQUE INDEX absences_now ON absences(node) WHERE back_at IS NULL;

-- Control plane: the Space's secrets, each name's latest record. A removal keeps the row without
-- a value, so the name's version goes on counting and never repeats.
CREATE TABLE secrets (
  name       TEXT PRIMARY KEY,
  version    INTEGER NOT NULL CHECK (version > 0),
  ciphertext TEXT                        -- Sealed value; absent once removed
) STRICT;

-- Control plane: the full nodes a secret's value is sealed to; none once it is removed.
CREATE TABLE secret_recipients (
  secret TEXT NOT NULL REFERENCES secrets(name),
  member TEXT NOT NULL REFERENCES members(node),
  PRIMARY KEY (secret, member)
) STRICT;

-- Node: this node's own secrets, written by its secrets store and sealed to this node only; they
-- never enter the control plane. A removal keeps the row as for the Space's secrets.
CREATE TABLE node_secrets (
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

-- Control plane: the owner's memories, each one's latest record. Forgetting a memory deletes its
-- row; nothing refers to one, for a request keeps its own copy of the text.
CREATE TABLE memories (
  id         TEXT PRIMARY KEY,
  text       TEXT NOT NULL,
  pinned     INTEGER NOT NULL CHECK (pinned IN (0, 1)), -- Whether every Round is offered it
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,              -- When it was saved or last corrected
  rev        INTEGER NOT NULL CHECK (rev > 0) -- One once saved, and one more with each correction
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

-- Control plane: every change of the holder of a root's tree, which began a new hold of the tree.
-- The first hold has no row: the node the root was created to run on has it.
CREATE TABLE holder_changes (
  root  TEXT NOT NULL REFERENCES root_directory(id),
  epoch INTEGER NOT NULL CHECK (epoch > 1), -- Which hold of the tree it began, without a gap
  node  TEXT NOT NULL REFERENCES members(node), -- The node that holds the tree in that hold
  cause TEXT NOT NULL,                   -- Serialized HolderChangeCause
  PRIMARY KEY (root, epoch)
) STRICT;

-- Who holds each tree now: the node its latest change of holder names, or the one its root was
-- created to run on.
CREATE VIEW tree_bindings AS
SELECT r.id AS root, COALESCE(c.node, r.node) AS node, COALESCE(c.epoch, 1) AS epoch
FROM root_directory r LEFT JOIN holder_changes c
  ON c.root = r.id AND c.epoch = (SELECT MAX(epoch) FROM holder_changes WHERE root = r.id);

-- Control plane: the archives of roots. An archived root keeps its entry in the directory and
-- gives up its name.
CREATE TABLE root_archives (
  root TEXT PRIMARY KEY REFERENCES root_directory(id),
  at   TEXT NOT NULL
) STRICT;

-- Control plane: who holds each channel account, by its latest hold. A node that lets go of it says
-- where its commits end, which are in `connection_commits`.
CREATE TABLE channel_accounts (
  account    TEXT PRIMARY KEY,           -- <protocol>:<account>
  node       TEXT NOT NULL REFERENCES members(node), -- The node that holds the account, or let go of it
  epoch      INTEGER NOT NULL CHECK (epoch > 0), -- Which hold of the account this is
  released   INTEGER NOT NULL CHECK (released IN (0, 1)), -- Whether the node let go of it
  end_epoch  INTEGER,                    -- The last commit then; absent when there never was one
  end_number INTEGER,
  CHECK ((end_epoch IS NULL) = (end_number IS NULL)),
  CHECK (released = 1 OR end_epoch IS NULL)
) STRICT;

-- Materialized: each row folds the Session's creation record, the archive of a child that took it,
-- and its own Log. Every node has a row for every root it saw unarchived: this node writes it when
-- it follows the control plane, and a child's with the commit to the tree that records its facts,
-- whichever node made that commit. Who executes a Session, and that its root is archived, are not
-- here: the control plane's tables say both for the whole tree. So a Session is archived when
-- either its row here or its root's record there says so.
CREATE TABLE sessions (
  id            TEXT PRIMARY KEY,
  root          TEXT NOT NULL REFERENCES root_directory(id), -- The root of its tree, itself for a root
  name          TEXT NOT NULL,
  created_at    TEXT NOT NULL,
  created_in    INTEGER NOT NULL,        -- The hold of its tree it was created in
  profile       TEXT NOT NULL,           -- Selected profile name
  working_dir_node TEXT NOT NULL,        -- Node owning the working directory
  working_dir_path TEXT NOT NULL,        -- Absolute UTF-8 working directory
  parent        TEXT REFERENCES sessions(id),
  archived_with_child_at TEXT,           -- When the archive of a child took it, itself or one it is under
  log_ended     INTEGER NOT NULL CHECK (log_ended IN (0, 1)), -- Whether it took the halt of its archive
  CHECK (parent IS NOT NULL OR archived_with_child_at IS NULL)
) STRICT;

-- A tree gives each name to one Session at a time. A child's name starts with its root's, which the
-- control plane gives to one unarchived root at a time, so no two unarchived Sessions share a name.
CREATE UNIQUE INDEX sessions_name_in_tree ON sessions(name, root)
WHERE archived_with_child_at IS NULL;

CREATE TABLE log (
  session_id TEXT NOT NULL REFERENCES sessions(id),
  epoch      INTEGER NOT NULL,
  seq        INTEGER NOT NULL,
  at         TEXT NOT NULL,
  body       TEXT NOT NULL,              -- Serialized EntryBody
  kind       TEXT GENERATED ALWAYS AS (json_extract(body, '$.kind')) VIRTUAL,
  event_id   TEXT GENERATED ALWAYS AS (CASE WHEN json_extract(body, '$.kind') = 'event_consumed' THEN json_extract(body, '$.event.id') END) VIRTUAL,
  account    TEXT GENERATED ALWAYS AS (CASE WHEN json_extract(body, '$.kind') = 'event_consumed' THEN json_extract(body, '$.event.source.protocol') || ':' || json_extract(body, '$.event.source.account') END) VIRTUAL, -- The channel account that brought the input; absent for any other
  plan       TEXT GENERATED ALWAYS AS (CASE WHEN json_extract(body, '$.kind') = 'attempt_started' THEN json_extract(body, '$.plan') END) VIRTUAL,
  call       TEXT GENERATED ALWAYS AS (json_extract(body, '$.call')) VIRTUAL, -- The call that starts or settles; absent for any other entry
  PRIMARY KEY (session_id, epoch, seq),
  FOREIGN KEY (plan) REFERENCES context_plans(hash)
) STRICT;

-- A Session takes an input once, and its Log alone says that it did. Nothing keeps two Sessions from
-- taking the same one: two nodes that are apart may each give a message of a channel to one of
-- theirs, and every node copies both.
CREATE UNIQUE INDEX log_event_id ON log(event_id, session_id) WHERE event_id IS NOT NULL;

-- A channel account's connection delivers what the Sessions say that took inputs from it. Their Logs
-- alone say which those are, for nodes that are apart may each give it to some.
CREATE INDEX log_account ON log(account, session_id) WHERE account IS NOT NULL;

-- What a Log says of a command in the background: a call settled with it, an input with the ID of the
-- call tells its end, and a halt after the call stops it.
CREATE INDEX log_call ON log(session_id, call, epoch, seq) WHERE call IS NOT NULL;
CREATE INDEX log_background ON log(session_id, call) WHERE json_extract(body, '$.background') IS NOT NULL;
CREATE INDEX log_halts ON log(session_id, epoch, seq) WHERE json_extract(body, '$.event.body.kind') = 'halt';

-- Tree commits: what the holder of each tree committed to it, in the order it did, which every
-- node's copy of the tree follows. A commit either appended entries to one Session's Log, which the
-- table above holds, or archived a child, which is recorded here alone. A Session is archived when
-- it or an ancestor is recorded here or among the archives of roots.
CREATE TABLE tree_commits (
  root        TEXT NOT NULL REFERENCES root_directory(id),
  epoch       INTEGER NOT NULL,
  number      INTEGER NOT NULL CHECK (number > 0), -- From one on through every hold, without a gap
  session_id  TEXT NOT NULL REFERENCES sessions(id), -- The Session whose Log got the entries, or the archived child
  first_seq   INTEGER,                   -- The first entry the commit appended; absent for an archive
  last_seq    INTEGER,                   -- The last entry it appended
  archived_at TEXT,                      -- When the child was archived; absent for entries
  archived_by TEXT,                      -- Serialized SessionRef of who asked for the archive; absent when the owner did
  PRIMARY KEY (root, epoch, number),
  FOREIGN KEY (session_id, epoch, first_seq) REFERENCES log(session_id, epoch, seq),
  FOREIGN KEY (session_id, epoch, last_seq) REFERENCES log(session_id, epoch, seq),
  CHECK ((first_seq IS NULL) = (last_seq IS NULL)),
  CHECK ((first_seq IS NULL) = (archived_at IS NOT NULL)),
  CHECK (archived_by IS NULL OR archived_at IS NOT NULL)
) STRICT;
CREATE INDEX tree_commits_child_archives ON tree_commits(session_id) WHERE archived_at IS NOT NULL;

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
  event_id       TEXT NOT NULL,
  session_id     TEXT NOT NULL REFERENCES sessions(id),
  event          TEXT NOT NULL,          -- Serialized Event, accepted here for a Session on any node
  came_from      TEXT,                   -- The node that gave it to this one, and has it as well; absent when it was accepted here
  UNIQUE (event_id, session_id)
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

-- The state of the connection of each channel account, and the commit that led to it. Every node
-- has a copy, as it has one of every tree. While a copy is behind, it may have commits after this
-- one, whose state is still to come.
CREATE TABLE connections (
  account TEXT PRIMARY KEY,
  epoch   INTEGER NOT NULL,
  number  INTEGER NOT NULL,
  state   TEXT NOT NULL
) STRICT;

-- What the holder of each channel account committed to its connection, in the order it did. Each
-- commit also led to a state, of which the last alone is kept, in `connections`. What the connection
-- is still busy with is there, and what it is done with is here.
--
-- A delivery has one final outcome, which contains no reply text. It stays when the entry that was
-- delivered does not: another node that takes the tree over may go on from before that entry.
CREATE TABLE connection_commits (
  account    TEXT NOT NULL,
  epoch      INTEGER NOT NULL,           -- The hold of the account it was made in
  number     INTEGER NOT NULL CHECK (number > 0), -- From one on through every hold, without a gap
  handled    TEXT,                       -- Serialized Handled; absent when only the state changed
  update_key TEXT GENERATED ALWAYS AS (json_extract(handled, '$.update')) VIRTUAL,
  delivered  TEXT GENERATED ALWAYS AS (json_extract(handled, '$.delivery.delivery.session') || ' ' || json_extract(handled, '$.delivery.delivery.pos')) VIRTUAL,
  outcome    TEXT GENERATED ALWAYS AS (json_extract(handled, '$.delivery.outcome.kind')) VIRTUAL,
  session    TEXT GENERATED ALWAYS AS (json_extract(handled, '$.session.id')) VIRTUAL,
  PRIMARY KEY (account, epoch, number)
) STRICT;
CREATE UNIQUE INDEX connection_updates ON connection_commits(account, update_key)
  WHERE update_key IS NOT NULL;
CREATE UNIQUE INDEX connection_deliveries ON connection_commits(account, delivered)
  WHERE delivered IS NOT NULL;
-- A Session may be here more than once, each time with another end of its Log: a node that did not
-- have the one before went on with it.
CREATE INDEX connection_sessions ON connection_commits(account, session)
  WHERE session IS NOT NULL;
CREATE INDEX connection_failures ON connection_commits(account, epoch, number)
  WHERE outcome IN ('failed', 'unknown');

-- Control plane: what was registered, the same on every node. Identities derive from
-- registrations, so no table here counts anything.

-- A registration groups accepted changes; each node's references may recover independently.
-- `node` is the member that offered it. `session` is the Session of the Agent that offered it,
-- which a node that joined after the Session's root was archived has no row for, so the name it had
-- then is recorded beside it.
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

-- What a registration did to a plugin. `name` is the one it gave the plugin, which `created` names
-- for the first time. `settings` are those it gave the plugin to run with, and `code` the code it
-- chose for it: a source directory, by the address of its files, with the SDK it was built with and
-- the bytes it was built into, or the host's factory code, which names no bytes because each node
-- runs its own host's. New `settings` alone leave the code an earlier registration chose.
CREATE TABLE registration_plugins (
  registration INTEGER NOT NULL REFERENCES registrations(id),
  plugin_id    TEXT NOT NULL,
  kind         TEXT NOT NULL
               CHECK (kind IN ('created', 'code', 'settings', 'renamed', 'removed')),
  name         TEXT,
  settings     TEXT,
  code         TEXT CHECK (code IN ('directory', 'factory')),
  tree         TEXT,
  sdk          TEXT,
  artifact     TEXT,
  PRIMARY KEY (registration, plugin_id),
  CHECK ((kind IN ('created', 'renamed')) = (name IS NOT NULL)),
  CHECK ((kind IN ('created', 'code', 'settings')) = (settings IS NOT NULL)),
  CHECK ((kind IN ('created', 'code')) = (code IS NOT NULL)),
  CHECK ((code IS 'directory') = (tree IS NOT NULL)),
  CHECK ((code IS 'directory') = (sdk IS NOT NULL)),
  CHECK ((code IS 'directory') = (artifact IS NOT NULL))
) STRICT;

-- The configuration a registration registered: the document, and the address of the exact file.
CREATE TABLE registration_configurations (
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

-- Each plugin's current and rollback references on this node, each in three columns, all absent when
-- there is none. `_kind` says what it runs: a generation, the settings the registration `_by` gave
-- the plugin, on the factory code `_factory` when they follow the host; or the factory code
-- `_factory` as itself, which the registration `_by` selected, or none when recovery reached it.
CREATE TABLE plugins (
  id               TEXT PRIMARY KEY,
  named_by         INTEGER,
  active_kind      TEXT CHECK (active_kind IN ('generation', 'factory')),
  active_by        INTEGER,
  active_factory   TEXT,
  rollback_kind    TEXT CHECK (rollback_kind IN ('generation', 'factory')),
  rollback_by      INTEGER,
  rollback_factory TEXT,
  FOREIGN KEY (named_by, id) REFERENCES registration_plugins(registration, plugin_id),
  FOREIGN KEY (active_by, id) REFERENCES registration_plugins(registration, plugin_id),
  FOREIGN KEY (rollback_by, id) REFERENCES registration_plugins(registration, plugin_id),
  CHECK (CASE active_kind WHEN 'generation' THEN active_by IS NOT NULL
                          WHEN 'factory' THEN active_factory IS NOT NULL
                          ELSE active_by IS NULL AND active_factory IS NULL END),
  CHECK (CASE rollback_kind WHEN 'generation' THEN rollback_by IS NOT NULL
                            WHEN 'factory' THEN rollback_factory IS NOT NULL
                            ELSE rollback_by IS NULL AND rollback_factory IS NULL END)
) STRICT;

-- Each generation's trial, health or failure on this node, with the code it ran: the bytes of its
-- source directory, or the factory code in `factory`.
CREATE TABLE generation_health (
  registration INTEGER NOT NULL,
  plugin_id    TEXT NOT NULL,
  factory      TEXT,
  status       TEXT NOT NULL CHECK (status IN ('trial', 'healthy', 'failed')),
  failure      TEXT,
  FOREIGN KEY (registration, plugin_id) REFERENCES registration_plugins(registration, plugin_id),
  CHECK ((status = 'failed') = (failure IS NOT NULL))
) STRICT;
CREATE UNIQUE INDEX generation_health_code
  ON generation_health(registration, plugin_id, ifnull(factory, ''));

-- The configuration that runs on this node.
CREATE TABLE config (
  singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
  active    INTEGER NOT NULL REFERENCES registration_configurations(registration)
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
  FOREIGN KEY (previous, plugin_id) REFERENCES registration_plugins(registration, plugin_id)
) STRICT;

-- The configuration a follow replaced on this node when it activated another, by the
-- registration the follow went through.
CREATE TABLE replaced_config (
  registration INTEGER PRIMARY KEY REFERENCES followed(registration),
  previous     INTEGER NOT NULL REFERENCES registration_configurations(registration)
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

-- The text a registration that changed `node/README.md` gave it, or NULL where it removed the
-- file.
CREATE TABLE node_readmes (
  registration INTEGER PRIMARY KEY REFERENCES node_registrations(number),
  text         TEXT
) STRICT;

-- What this node built from the files at `tree` with an SDK. Reuse is a build policy, not a promise
-- of bit-identical recompilation.
CREATE TABLE builds (
  tree       TEXT NOT NULL,
  sdk        TEXT NOT NULL,
  artifact   TEXT NOT NULL,
  toolchain  TEXT NOT NULL,
  created_at TEXT NOT NULL,
  PRIMARY KEY (tree, sdk)
) STRICT;

-- The navigation manual of the plugin source at `tree`, rendered from rustdoc when it was built.
CREATE TABLE manuals (
  tree   TEXT PRIMARY KEY,
  manual TEXT NOT NULL
) STRICT;

-- Node: what this node's home last took from or gave to the Space's registrations, one row per
-- Space unit present in the baseline; `plugin_id` is set only for `plugins/<name>` rows, so that
-- the home takes up a plugin's new name, wherever that was registered.
CREATE TABLE home_baselines (
  path      TEXT PRIMARY KEY,
  content   TEXT NOT NULL,
  plugin_id TEXT
) STRICT;
