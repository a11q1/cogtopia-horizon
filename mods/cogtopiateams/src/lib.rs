//! `cogtopiateams` P0: persistent teams, without claims, chunks, quests or a
//! GUI.
//!
//! This mod owns one attachment key, `cogtopiateams:teams`, on
//! [`Holder::Level`]. It stores a validated set of teams, the owner and members
//! of each (UUIDs), pending invitations (UUID or name tokens) and the reverse
//! index from a player UUID to their team. `/team create|invite|join|leave|
//! info|kick|disband` edits and prints that state. `/team admin disband` is the
//! level-2 operator escape hatch.
//!
//! It deliberately does **not** implement territory claims, chunk protection,
//! alliances, quests, ranks, a GUI or any compatibility layer for the original
//! team mod: those need APIs that do not exist yet, or belong to a later
//! workstream (see `README.md` and `docs/horizon-api-gaps.md`).
//!
//! NBT schema, version 1:
//!
//! | Field | NBT type | Meaning |
//! | --- | --- | --- |
//! | `version` | `Int` | schema version, currently `1` |
//! | `teams` | `Compound<String -> Compound>` | team name -> team record |
//! | `player_team` | `Compound<String -> String>` | player UUID -> team name |
//!
//! A team record is:
//!
//! | Field | NBT type | Meaning |
//! | --- | --- | --- |
//! | `name` | `String` | display name, equal to its key in `teams` |
//! | `owner_uuid` | `String` | canonical hyphenated UUID of the owner |
//! | `members` | `List<String>` | canonical UUIDs, owner included, 1..=64 |
//! | `invites` | `List<String>` | `uuid:<uuid>` or `name:<lowercase name>` tokens |
//! | `created_at` | `Long` | level game time of creation |
//!
//! `Compound` is a `BTreeMap` and every list is encoded from a `BTreeSet`, so
//! the encoding is sorted and deterministic. Team names, UUIDs and invite
//! tokens are ASCII, where Java's UTF-16 order and byte order agree.
use std::collections::{BTreeMap, BTreeSet};

use mod_api::{
    AttachmentCodec, AttachmentError, AttachmentType, Command, CommandArgumentValue,
    CommandInvocation, CommandSource, Compound, Flow, Holder, Hooks, Host, PlayerRef,
    RegisterCommandsEvent, RunModCommandEvent, ServerHost, Tag, Text,
};

/// The attachment name, under the manifest-owned `cogtopiateams` namespace.
const ATTACHMENT_NAME: &str = "teams";
/// NBT schema version written by this build.
const SCHEMA_VERSION: i32 = 1;
/// P0 bound for the number of teams.
const MAX_TEAMS: usize = 256;
/// P0 bound for the members of one team, owner included.
const MAX_MEMBERS: usize = 64;
/// P0 bound for the pending invitations of one team.
const MAX_INVITES: usize = 64;
/// P0 bound for a team name, in Unicode scalar values.
const MAX_TEAM_NAME_CHARS: usize = 32;
/// Vanilla's account-name bound.
const MAX_PLAYER_NAME_CHARS: usize = 16;
/// The prefix of an invitation that names an account.
const UUID_INVITE: &str = "uuid:";
/// The prefix of an invitation that names an offline player.
const NAME_INVITE: &str = "name:";
/// The usage line shown for an unknown `/team` subcommand.
const USAGE: &str = "usage: /team create <name> | /team invite <player> | /team join <name> | /team leave | /team info [<name>] | /team kick <player> | /team disband";

/// One team, decoded from the saved attachment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Team {
    name: String,
    owner_uuid: String,
    members: BTreeSet<String>,
    invites: BTreeSet<String>,
    created_at: i64,
}

impl Team {
    /// The team's display name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The canonical UUID of the owner.
    pub fn owner_uuid(&self) -> &str {
        &self.owner_uuid
    }

    /// The canonical UUIDs of the members, the owner included, sorted.
    pub fn members(&self) -> &BTreeSet<String> {
        &self.members
    }

    /// The pending invitation tokens, sorted.
    pub fn invites(&self) -> &BTreeSet<String> {
        &self.invites
    }

    /// The level game time of creation.
    pub fn created_at(&self) -> i64 {
        self.created_at
    }

    /// The number of members, owner included.
    pub fn member_count(&self) -> usize {
        self.members.len()
    }

    /// Whether `uuid` owns this team.
    pub fn is_owner(&self, uuid: &str) -> bool {
        self.owner_uuid == uuid
    }

    /// Whether `uuid` is a member of this team.
    pub fn has_member(&self, uuid: &str) -> bool {
        self.members.contains(uuid)
    }
}

/// The whole saved team state of a level.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TeamsState {
    teams: BTreeMap<String, Team>,
    player_team: BTreeMap<String, String>,
}

impl TeamsState {
    /// The empty state, used as the attachment default.
    pub fn empty() -> Self {
        Self::default()
    }

    /// The teams in deterministic name order.
    pub fn teams(&self) -> &BTreeMap<String, Team> {
        &self.teams
    }

    /// The number of teams.
    pub fn len(&self) -> usize {
        self.teams.len()
    }

    /// Whether no team exists.
    pub fn is_empty(&self) -> bool {
        self.teams.is_empty()
    }

    /// The reverse index from player UUID to team name.
    pub fn player_team(&self) -> &BTreeMap<String, String> {
        &self.player_team
    }

    /// The team whose name matches `name`, case-insensitively.
    pub fn team(&self, name: &str) -> Option<&Team> {
        self.team_key(name).and_then(|key| self.teams.get(key))
    }

    /// The team `uuid` belongs to, if any.
    pub fn team_of(&self, uuid: &str) -> Option<&Team> {
        self.player_team
            .get(uuid)
            .and_then(|name| self.teams.get(name))
    }

    /// The name of the team `uuid` belongs to, if any.
    pub fn team_name_of(&self, uuid: &str) -> Option<&str> {
        self.player_team.get(uuid).map(String::as_str)
    }

    /// Create a team owned by `owner_uuid`. The owner is its first member.
    ///
    /// Refuses an invalid or duplicate name (case-insensitively), an owner who
    /// already belongs to a team, and a state already holding [`MAX_TEAMS`].
    pub fn create(&mut self, name: &str, owner_uuid: &str, now: i64) -> Result<(), String> {
        validate_team_name(name)?;
        let owner = canonical_uuid(owner_uuid)?;
        if let Some(current) = self.player_team.get(&owner) {
            return Err(format!(
                "you are already in team {current}; leave or disband it first"
            ));
        }
        if self.team_key(name).is_some() {
            return Err(format!("a team named {name} already exists"));
        }
        if self.teams.len() >= MAX_TEAMS {
            return Err(format!(
                "the server already holds {MAX_TEAMS} teams; disband one first"
            ));
        }
        let mut members = BTreeSet::new();
        members.insert(owner.clone());
        self.teams.insert(
            name.to_owned(),
            Team {
                name: name.to_owned(),
                owner_uuid: owner.clone(),
                members,
                invites: BTreeSet::new(),
                created_at: now.max(0),
            },
        );
        self.player_team.insert(owner, name.to_owned());
        Ok(())
    }

    /// Add `token` to the invitations of `team_name`, if `actor_uuid` owns it.
    ///
    /// Returns whether the invitation was new. An invitation for a UUID that
    /// is already a member is refused; re-inviting the same token is a no-op.
    pub fn invite(
        &mut self,
        team_name: &str,
        actor_uuid: &str,
        token: &str,
    ) -> Result<bool, String> {
        validate_invite_token(token)?;
        let key = self
            .team_key(team_name)
            .ok_or_else(|| format!("unknown team {team_name}"))?
            .to_owned();
        let team = self
            .teams
            .get_mut(&key)
            .ok_or_else(|| format!("unknown team {key}"))?;
        if !team.is_owner(actor_uuid) {
            return Err("only the owner may invite players".to_owned());
        }
        if let Some(uuid) = token_uuid(token)
            && team.members.contains(uuid)
        {
            return Err("that player is already a member".to_owned());
        }
        if team.invites.contains(token) {
            return Ok(false);
        }
        if team.invites.len() >= MAX_INVITES {
            return Err(format!(
                "this team already holds {MAX_INVITES} invitations; wait for one to be used"
            ));
        }
        team.invites.insert(token.to_owned());
        Ok(true)
    }

    /// Join `team_name` as `player_uuid`, consuming an invitation.
    ///
    /// The UUID token is checked first, then the lowercase name token. Refuses
    /// a player already in a team, an unknown team, a full team, and a player
    /// with no invitation.
    pub fn join(
        &mut self,
        team_name: &str,
        player_uuid: &str,
        player_name: &str,
    ) -> Result<(), String> {
        let key = self
            .team_key(team_name)
            .ok_or_else(|| format!("unknown team {team_name}"))?
            .to_owned();
        if let Some(current) = self.player_team.get(player_uuid) {
            return Err(format!(
                "you are already in team {current}; leave it before joining another"
            ));
        }
        let uuid_token = uuid_invite(player_uuid);
        let name_token = name_invite(player_name);
        let team = self
            .teams
            .get_mut(&key)
            .ok_or_else(|| format!("unknown team {key}"))?;
        if team.member_count() >= MAX_MEMBERS {
            return Err(format!(
                "team {key} is full ({MAX_MEMBERS} members); ask the owner to free a slot"
            ));
        }
        let mut invited = team.invites.remove(&uuid_token);
        if let Some(token) = &name_token {
            invited |= team.invites.remove(token);
        }
        if !invited {
            return Err(format!(
                "you need an invitation to {key}; ask the owner to invite you"
            ));
        }
        team.members.insert(player_uuid.to_owned());
        self.player_team.insert(player_uuid.to_owned(), key);
        Ok(())
    }

    /// Leave the team `player_uuid` belongs to. Returns its name.
    ///
    /// The owner must disband the team instead: P0 has no ownership transfer.
    pub fn leave(&mut self, player_uuid: &str) -> Result<String, String> {
        let key = self
            .player_team
            .get(player_uuid)
            .cloned()
            .ok_or_else(|| "you are not in a team".to_owned())?;
        let team = self
            .teams
            .get_mut(&key)
            .ok_or_else(|| format!("team {key} is missing from the state"))?;
        if team.is_owner(player_uuid) {
            return Err(
                "the owner cannot leave; disband the team (ownership transfer is not implemented)"
                    .to_owned(),
            );
        }
        if !team.members.remove(player_uuid) {
            return Err(format!(
                "team {key} does not list you as a member; the saved state is inconsistent"
            ));
        }
        self.player_team.remove(player_uuid);
        Ok(key)
    }

    /// Remove `target_uuid` from `team_name`, if `actor_uuid` owns it.
    ///
    /// The owner cannot be kicked.
    pub fn kick(
        &mut self,
        team_name: &str,
        actor_uuid: &str,
        target_uuid: &str,
    ) -> Result<(), String> {
        let key = self
            .team_key(team_name)
            .ok_or_else(|| format!("unknown team {team_name}"))?
            .to_owned();
        let team = self
            .teams
            .get_mut(&key)
            .ok_or_else(|| format!("unknown team {key}"))?;
        if !team.is_owner(actor_uuid) {
            return Err("only the owner may kick players".to_owned());
        }
        if team.is_owner(target_uuid) {
            return Err("the owner cannot be kicked; disband the team instead".to_owned());
        }
        if !team.members.remove(target_uuid) {
            return Err("that player is not a member of your team".to_owned());
        }
        self.player_team.remove(target_uuid);
        Ok(())
    }

    /// Disband `team_name`, if `actor_uuid` owns it. Returns the number of
    /// members whose reverse index was removed.
    pub fn disband(&mut self, team_name: &str, actor_uuid: &str) -> Result<usize, String> {
        let key = self
            .team_key(team_name)
            .ok_or_else(|| format!("unknown team {team_name}"))?
            .to_owned();
        let team = self
            .teams
            .get(&key)
            .ok_or_else(|| format!("unknown team {key}"))?;
        if !team.is_owner(actor_uuid) {
            return Err("only the owner may disband the team".to_owned());
        }
        Ok(self.remove_team(&key))
    }

    /// Operator-only disband: no ownership check. Returns the number of
    /// members whose reverse index was removed.
    pub fn force_disband(&mut self, team_name: &str) -> Result<usize, String> {
        let key = self
            .team_key(team_name)
            .ok_or_else(|| format!("unknown team {team_name}"))?
            .to_owned();
        Ok(self.remove_team(&key))
    }

    fn remove_team(&mut self, key: &str) -> usize {
        let Some(team) = self.teams.remove(key) else {
            return 0;
        };
        for member in &team.members {
            self.player_team.remove(member);
        }
        team.members.len()
    }

    fn team_key(&self, name: &str) -> Option<&str> {
        self.teams
            .keys()
            .find(|key| key.eq_ignore_ascii_case(name))
            .map(String::as_str)
    }

    /// Encode the payload in the documented schema. Every value this build
    /// constructs is already valid; [`Self::decode`] is the validating side.
    pub fn encode(&self) -> Compound {
        let mut nbt = Compound::new();
        nbt.insert("version".into(), Tag::Int(SCHEMA_VERSION));

        let mut teams = Compound::new();
        for (key, team) in &self.teams {
            let mut record = Compound::new();
            record.insert("name".into(), Tag::String(team.name.as_str().into()));
            record.insert(
                "owner_uuid".into(),
                Tag::String(team.owner_uuid.as_str().into()),
            );
            record.insert(
                "members".into(),
                Tag::List(
                    team.members
                        .iter()
                        .map(|uuid| Tag::String(uuid.as_str().into()))
                        .collect(),
                ),
            );
            record.insert(
                "invites".into(),
                Tag::List(
                    team.invites
                        .iter()
                        .map(|token| Tag::String(token.as_str().into()))
                        .collect(),
                ),
            );
            record.insert("created_at".into(), Tag::Long(team.created_at));
            teams.insert(key.as_str().into(), Tag::Compound(record));
        }
        nbt.insert("teams".into(), Tag::Compound(teams));

        let mut player_team = Compound::new();
        for (uuid, team) in &self.player_team {
            player_team.insert(uuid.as_str().into(), Tag::String(team.as_str().into()));
        }
        nbt.insert("player_team".into(), Tag::Compound(player_team));
        nbt
    }

    /// Decode and validate a saved payload. Every failure is a readable
    /// message; no field is indexed before its type, length or content is
    /// checked, and this never panics.
    pub fn decode(nbt: &Compound) -> Result<Self, String> {
        let version = match field(nbt, "version") {
            Some(Tag::Int(value)) => *value,
            Some(_) => return Err("version must be an int".to_owned()),
            None => return Err("missing version".to_owned()),
        };
        if version != SCHEMA_VERSION {
            return Err(format!("unsupported version {version}"));
        }

        let entries = match field(nbt, "teams") {
            Some(Tag::Compound(entries)) => entries,
            Some(_) => return Err("teams must be a compound".to_owned()),
            None => return Err("missing teams".to_owned()),
        };
        if entries.len() > MAX_TEAMS {
            return Err(format!(
                "teams holds {} entries; the P0 limit is {MAX_TEAMS}",
                entries.len()
            ));
        }

        let mut teams = BTreeMap::new();
        let mut lowercase_names = BTreeSet::new();
        for (key, value) in entries {
            let key_name = key
                .to_string()
                .map_err(|_| "teams contains a key that is not valid UTF-16".to_owned())?;
            validate_team_name(&key_name)?;
            let Tag::Compound(record) = value else {
                return Err(format!("team {key_name} must be a compound"));
            };
            let team = decode_team(&key_name, record)?;
            if !lowercase_names.insert(team.name.to_ascii_lowercase()) {
                return Err(format!(
                    "team name {} duplicates another team, ignoring case",
                    team.name
                ));
            }
            teams.insert(key_name, team);
        }

        let entries = match field(nbt, "player_team") {
            Some(Tag::Compound(entries)) => entries,
            Some(_) => return Err("player_team must be a compound".to_owned()),
            None => return Err("missing player_team".to_owned()),
        };
        if entries.len() > MAX_TEAMS * MAX_MEMBERS {
            return Err(format!(
                "player_team holds {} entries; the P0 limit is {}",
                entries.len(),
                MAX_TEAMS * MAX_MEMBERS
            ));
        }

        let mut player_team = BTreeMap::new();
        for (key, value) in entries {
            let uuid = key
                .to_string()
                .map_err(|_| "player_team contains a key that is not valid UTF-16".to_owned())?;
            canonical_uuid(&uuid)?;
            let Tag::String(team) = value else {
                return Err(format!("the team of {uuid} must be a string"));
            };
            let team_name = team
                .to_string()
                .map_err(|_| format!("the team of {uuid} is not valid UTF-16"))?;
            let Some(record) = teams.get(&team_name) else {
                return Err(format!("player {uuid} names unknown team {team_name}"));
            };
            if !record.members.contains(&uuid) {
                return Err(format!(
                    "player {uuid} maps to {team_name}, which does not list them as a member"
                ));
            }
            player_team.insert(uuid, team_name);
        }

        // Bidirectional consistency: every member has their reverse entry, and
        // the loop above already refused an entry for a non-member.
        for team in teams.values() {
            for member in &team.members {
                match player_team.get(member) {
                    Some(name) if name == &team.name => {}
                    _ => {
                        return Err(format!(
                            "member {member} of {} is missing from player_team",
                            team.name
                        ));
                    }
                }
            }
        }

        Ok(Self { teams, player_team })
    }
}

fn decode_team(key_name: &str, record: &Compound) -> Result<Team, String> {
    let name = string_field(record, "name")?;
    if name != key_name {
        return Err(format!(
            "team key {key_name} does not match its name field {name}"
        ));
    }
    let owner_uuid = string_field(record, "owner_uuid")?;
    canonical_uuid(&owner_uuid)?;

    let members = uuid_set(record, "members")?;
    if members.is_empty() {
        return Err(format!("team {name} has no member"));
    }
    if members.len() > MAX_MEMBERS {
        return Err(format!(
            "team {name} has {} members; the P0 limit is {MAX_MEMBERS}",
            members.len()
        ));
    }
    if !members.contains(&owner_uuid) {
        return Err(format!("team {name} does not list its owner as a member"));
    }

    let invites = invite_set(record)?;
    if let Some(member) = invites
        .iter()
        .filter_map(|token| token_uuid(token))
        .find(|uuid| members.contains(*uuid))
    {
        return Err(format!(
            "team {name} invites {member}, who is already a member"
        ));
    }

    let created_at = match field(record, "created_at") {
        Some(Tag::Long(value)) => *value,
        Some(_) => return Err(format!("team {name} has a non-long created_at")),
        None => return Err(format!("team {name} has no created_at")),
    };
    if created_at < 0 {
        return Err(format!("team {name} has a negative created_at"));
    }

    Ok(Team {
        name: name.to_owned(),
        owner_uuid,
        members,
        invites,
        created_at,
    })
}

fn uuid_set(record: &Compound, what: &str) -> Result<BTreeSet<String>, String> {
    let raw = string_list(record, what)?;
    let count = raw.len();
    let mut set = BTreeSet::new();
    for uuid in raw {
        canonical_uuid(&uuid)?;
        if !set.insert(uuid) {
            return Err(format!("{what} holds the same UUID twice"));
        }
    }
    if count != set.len() {
        return Err(format!("{what} holds the same UUID twice"));
    }
    Ok(set)
}

fn invite_set(record: &Compound) -> Result<BTreeSet<String>, String> {
    let raw = string_list(record, "invites")?;
    if raw.len() > MAX_INVITES {
        return Err(format!(
            "invites holds {} entries; the P0 limit is {MAX_INVITES}",
            raw.len()
        ));
    }
    let mut set = BTreeSet::new();
    for token in raw {
        validate_invite_token(&token)?;
        if !set.insert(token) {
            return Err("invites holds the same token twice".to_owned());
        }
    }
    Ok(set)
}

fn string_list(record: &Compound, what: &str) -> Result<Vec<String>, String> {
    match field(record, what) {
        Some(Tag::List(items)) => {
            let mut values = Vec::with_capacity(items.len());
            for item in items {
                let Tag::String(value) = item else {
                    return Err(format!("{what} must hold strings"));
                };
                values.push(
                    value
                        .to_string()
                        .map_err(|_| format!("{what} holds a string that is not valid UTF-16"))?,
                );
            }
            Ok(values)
        }
        Some(_) => Err(format!("{what} must be a list")),
        None => Err(format!("missing {what}")),
    }
}

fn string_field(record: &Compound, key: &str) -> Result<String, String> {
    match field(record, key) {
        Some(Tag::String(value)) => value
            .to_string()
            .map_err(|_| format!("{key} is not valid UTF-16")),
        Some(_) => Err(format!("{key} must be a string")),
        None => Err(format!("missing {key}")),
    }
}

/// The one attachment key of this mod. `copy_on_death` and `sync` are off: the
/// value belongs to a level, not a player, and P0 has no client to feed.
static TEAMS: AttachmentType<TeamsState> = AttachmentType {
    namespace: "cogtopiateams",
    name: ATTACHMENT_NAME,
    default: TeamsState::empty,
    codec: Some(AttachmentCodec {
        encode: encode_attachment,
        decode: decode_attachment,
    }),
    copy_on_death: false,
    sync: false,
};

fn encode_attachment(state: &TeamsState) -> Result<Compound, AttachmentError> {
    Ok(state.encode())
}

fn decode_attachment(nbt: &Compound) -> Result<TeamsState, AttachmentError> {
    TeamsState::decode(nbt).map_err(|_| AttachmentError::Decode)
}

#[derive(Default)]
struct Mod;

#[mod_api::horizon_mod]
impl Hooks for Mod {
    /// Every `/team` usage is open to players (level 0); ownership and
    /// invitations are enforced by the state, not by operator level. The one
    /// exception is `/team admin disband`, the level-2 operator override.
    fn register_commands(&self, _host: &mut dyn ServerHost, event: &mut RegisterCommandsEvent<'_>) {
        event.commands.push(Command::new("team create <name:word>"));
        event
            .commands
            .push(Command::new("team invite <player:word>"));
        event.commands.push(Command::new("team join <name:word>"));
        event.commands.push(Command::new("team leave"));
        event.commands.push(Command::new("team info"));
        event.commands.push(Command::new("team info <name:word>"));
        event.commands.push(Command::new("team kick <player:word>"));
        event.commands.push(Command::new("team disband"));
        event
            .commands
            .push(Command::op("team admin disband <name:word>", 2));
    }

    /// Execute an already parsed `/team` usage. The server has checked the
    /// usage's permission level and parsed the word arguments before this
    /// runs.
    fn run_mod_command(
        &self,
        host: &mut dyn ServerHost,
        event: &mut RunModCommandEvent<'_>,
    ) -> Flow {
        if event.command.literals.first().map(String::as_str) != Some("team") {
            return Flow::Continue;
        }
        let outcome = match event.command.literals.get(1).map(String::as_str) {
            Some("create") => create_command(host, event),
            Some("invite") => invite_command(host, event),
            Some("join") => join_command(host, event),
            Some("leave") => leave_command(host, event),
            Some("info") => info_command(host, event),
            Some("kick") => kick_command(host, event),
            Some("disband") => disband_command(host, event),
            Some("admin") => admin_command(host, event),
            _ => Err(USAGE.to_owned()),
        };
        match outcome {
            Ok(lines) => {
                for line in lines {
                    if !line.is_empty() {
                        let _ = host.commands().feedback(Text::literal(line));
                    }
                }
            }
            Err(error) => {
                let _ = host
                    .commands()
                    .feedback(Text::literal(format!("team: {error}")));
            }
        }
        Flow::Cancel
    }
}

/// `/team create <name>` for the executing player.
fn create_command(
    host: &mut dyn ServerHost,
    event: &RunModCommandEvent<'_>,
) -> Result<Vec<String>, String> {
    let player = player_source(event)?;
    let name = word_argument(event.command, "name")?;
    let uuid = format_uuid(player.uuid());
    let mut state = load(host)?;
    state.create(&name, &uuid, now(host, player))?;
    save(host, &state)?;
    Ok(vec![format!(
        "team: created {name}; you are the owner of {} member(s)",
        state.team(&name).map_or(1, Team::member_count)
    )])
}

/// `/team invite <player>` for the owner of their team.
fn invite_command(
    host: &mut dyn ServerHost,
    event: &RunModCommandEvent<'_>,
) -> Result<Vec<String>, String> {
    let actor = player_source(event)?;
    let target = word_argument(event.command, "player")?;
    let actor_uuid = format_uuid(actor.uuid());
    let actor_name = actor.name(host).unwrap_or_default();
    let online = online_players(host);
    let mut state = load(host)?;
    let team_name = state
        .team_name_of(&actor_uuid)
        .ok_or_else(|| "you are not in a team".to_owned())?
        .to_owned();

    let token = if let Ok(uuid) = parse_uuid(&target) {
        let target_uuid = format_uuid(uuid);
        if target_uuid == actor_uuid {
            return Err("you cannot invite yourself".to_owned());
        }
        uuid_invite(&target_uuid)
    } else if let Some((uuid, _)) = online_by_name(&online, &target) {
        if uuid == actor_uuid {
            return Err("you cannot invite yourself".to_owned());
        }
        uuid_invite(&uuid)
    } else {
        validate_player_name(&target)?;
        if target.eq_ignore_ascii_case(&actor_name) {
            return Err("you cannot invite yourself".to_owned());
        }
        format!("{NAME_INVITE}{}", target.to_ascii_lowercase())
    };

    let added = state.invite(&team_name, &actor_uuid, &token)?;
    if !added {
        return Ok(vec![format!(
            "team: {target} is already invited to {team_name}"
        )]);
    }
    save(host, &state)?;
    Ok(vec![format!(
        "team: invited {target} to {team_name} ({token})"
    )])
}

/// `/team join <name>` for an invited player.
fn join_command(
    host: &mut dyn ServerHost,
    event: &RunModCommandEvent<'_>,
) -> Result<Vec<String>, String> {
    let player = player_source(event)?;
    let name = word_argument(event.command, "name")?;
    let uuid = format_uuid(player.uuid());
    let player_name = player.name(host).unwrap_or_default();
    let mut state = load(host)?;
    state.join(&name, &uuid, &player_name)?;
    let joined = state
        .team_name_of(&uuid)
        .unwrap_or(name.as_str())
        .to_owned();
    save(host, &state)?;
    Ok(vec![format!(
        "team: joined {joined} ({} member(s))",
        state.team(&joined).map_or(0, Team::member_count)
    )])
}

/// `/team leave` for a non-owner member.
fn leave_command(
    host: &mut dyn ServerHost,
    event: &RunModCommandEvent<'_>,
) -> Result<Vec<String>, String> {
    let player = player_source(event)?;
    let uuid = format_uuid(player.uuid());
    let mut state = load(host)?;
    let team_name = state.leave(&uuid)?;
    save(host, &state)?;
    Ok(vec![format!("team: left {team_name}")])
}

/// `/team info [<name>]`: the viewer's team, or a named team.
fn info_command(
    host: &mut dyn ServerHost,
    event: &RunModCommandEvent<'_>,
) -> Result<Vec<String>, String> {
    let viewer = match event.source {
        CommandSource::Player { player, .. } => Some(*player),
        _ => None,
    };
    let requested = event
        .command
        .argument("name")
        .map(|_| word_argument(event.command, "name"))
        .transpose()?;
    let state = load(host)?;
    let viewer_uuid = viewer.map(|player| format_uuid(player.uuid()));
    let team = match requested {
        Some(name) => state
            .team(&name)
            .ok_or_else(|| format!("unknown team {name}"))?,
        None => {
            let uuid = viewer_uuid
                .as_deref()
                .ok_or_else(|| "run this as a player, or name a team".to_owned())?;
            state
                .team_of(uuid)
                .ok_or_else(|| "you are not in a team; use /team info <name>".to_owned())?
        }
    };
    Ok(format_info(host, team, viewer_uuid.as_deref()))
}

/// `/team kick <player>` for the owner, by online name or offline UUID.
fn kick_command(
    host: &mut dyn ServerHost,
    event: &RunModCommandEvent<'_>,
) -> Result<Vec<String>, String> {
    let actor = player_source(event)?;
    let target = word_argument(event.command, "player")?;
    let actor_uuid = format_uuid(actor.uuid());
    let online = online_players(host);
    let target_uuid = if let Ok(uuid) = parse_uuid(&target) {
        format_uuid(uuid)
    } else if let Some((uuid, _)) = online_by_name(&online, &target) {
        uuid
    } else {
        return Err(format!(
            "no online player named {target}; use the UUID shown by /team info to kick an offline member"
        ));
    };

    let mut state = load(host)?;
    let team_name = state
        .team_name_of(&actor_uuid)
        .ok_or_else(|| "you are not in a team".to_owned())?
        .to_owned();
    state.kick(&team_name, &actor_uuid, &target_uuid)?;
    save(host, &state)?;
    Ok(vec![format!("team: kicked {target_uuid} from {team_name}")])
}

/// `/team disband` for the owner.
fn disband_command(
    host: &mut dyn ServerHost,
    event: &RunModCommandEvent<'_>,
) -> Result<Vec<String>, String> {
    let actor = player_source(event)?;
    let actor_uuid = format_uuid(actor.uuid());
    let mut state = load(host)?;
    let team_name = state
        .team_name_of(&actor_uuid)
        .ok_or_else(|| "you are not in a team".to_owned())?
        .to_owned();
    let removed = state.disband(&team_name, &actor_uuid)?;
    save(host, &state)?;
    Ok(vec![format!(
        "team: disbanded {team_name}; {removed} member(s) released"
    )])
}

/// `/team admin disband <name>` for operators of level 2 and above.
fn admin_command(
    host: &mut dyn ServerHost,
    event: &RunModCommandEvent<'_>,
) -> Result<Vec<String>, String> {
    if event.command.literals.get(2).map(String::as_str) != Some("disband") {
        return Err(USAGE.to_owned());
    }
    let name = word_argument(event.command, "name")?;
    let mut state = load(host)?;
    let removed = state.force_disband(&name)?;
    save(host, &state)?;
    Ok(vec![format!(
        "team: disbanded {name} by operator order; {removed} member(s) released"
    )])
}

/// The lines of `/team info`, in deterministic order.
fn format_info(host: &mut dyn ServerHost, team: &Team, viewer_uuid: Option<&str>) -> Vec<String> {
    let online = online_players(host);
    let mut lines = vec![format!(
        "team: {} - {}/{} members, created at {}",
        team.name(),
        team.member_count(),
        MAX_MEMBERS,
        team.created_at()
    )];
    lines.push(format!(
        "  owner: {}",
        player_label(team.owner_uuid(), &online)
    ));
    for member in team.members() {
        if member != team.owner_uuid() {
            lines.push(format!("  member: {}", player_label(member, &online)));
        }
    }
    lines.push(format!("  invites: {}", team.invites().len()));
    if viewer_uuid.is_some_and(|uuid| team.is_owner(uuid)) {
        for token in team.invites() {
            lines.push(format!("  invite: {token}"));
        }
    }
    lines
}

fn player_label(uuid: &str, online: &BTreeMap<String, String>) -> String {
    match online.get(uuid) {
        Some(name) => format!("{name} ({uuid})"),
        None => uuid.to_owned(),
    }
}

/// The executing player, or a refusal for the console, a command block or a
/// function without a player source.
fn player_source(event: &RunModCommandEvent<'_>) -> Result<PlayerRef, String> {
    match event.source {
        CommandSource::Player { player, .. } => Ok(*player),
        _ => Err("run this as a player; teams belong to players".to_owned()),
    }
}

/// Read `<name:word>` as text. The dispatcher delivers `word` as `String`.
fn word_argument(inv: &CommandInvocation, name: &str) -> Result<String, String> {
    match inv.argument(name) {
        Some(CommandArgumentValue::String(text)) => Ok(text.clone()),
        Some(_) => Err(format!("{name} must be a word")),
        None => Err(format!("missing argument <{name}>")),
    }
}

/// The players online, mapped from canonical UUID to name.
fn online_players(host: &dyn ServerHost) -> BTreeMap<String, String> {
    let host_ref: &dyn Host = host;
    host.players()
        .server_players()
        .into_iter()
        .filter_map(|player| {
            let name = player.name(host_ref)?;
            Some((format_uuid(player.uuid()), name))
        })
        .collect()
}

/// An online player by account name, case-insensitively, as `(uuid, name)`.
fn online_by_name(online: &BTreeMap<String, String>, name: &str) -> Option<(String, String)> {
    online
        .iter()
        .find(|(_, current)| current.eq_ignore_ascii_case(name))
        .map(|(uuid, current)| (uuid.clone(), current.clone()))
}

/// The state of the level the command runs in.
///
/// The SDK exposes no server-global attachment holder: [`Holder::Level`] is
/// the level in place for the hook. On a single-dimension world this is the
/// global state; on a multi-dimension server each dimension has its own (see
/// `README.md`). A saved payload that does not decode is an error, never a
/// silent default.
fn load(host: &mut dyn ServerHost) -> Result<TeamsState, String> {
    TEAMS
        .get_existing(host.attachments(), Holder::Level)
        .map(|state| state.unwrap_or_default())
        .map_err(|error| format!("cannot read the saved teams: {error:?}"))
}

/// Persist the state through the attachment codec.
fn save(host: &mut dyn ServerHost, state: &TeamsState) -> Result<(), String> {
    TEAMS
        .set(host.attachments(), Holder::Level, state.clone())
        .map_err(|error| format!("cannot save the teams: {error:?}"))
}

/// The level game time of the command's player.
#[cfg(not(test))]
fn now(host: &dyn Host, player: PlayerRef) -> i64 {
    player
        .level(host)
        .and_then(|level| level.game_time(host))
        .unwrap_or(0)
}

#[cfg(test)]
thread_local! {
    static TEST_NOW: std::cell::Cell<i64> = const { std::cell::Cell::new(42) };
}

#[cfg(test)]
fn now(_: &dyn Host, _: PlayerRef) -> i64 {
    TEST_NOW.with(|clock| clock.get())
}

/// Validate a team name: 1..=32 characters, ASCII letters, digits and `_ - . +`.
fn validate_team_name(name: &str) -> Result<(), String> {
    let length = name.chars().count();
    if length == 0 {
        return Err("a team name must not be empty".to_owned());
    }
    if length > MAX_TEAM_NAME_CHARS {
        return Err(format!(
            "a team name is at most {MAX_TEAM_NAME_CHARS} characters"
        ));
    }
    if !name.chars().all(|character| {
        character.is_ascii_alphanumeric() || matches!(character, '_' | '-' | '.' | '+')
    }) {
        return Err(format!(
            "team name {name:?} may only contain ASCII letters, digits and _ - . +"
        ));
    }
    Ok(())
}

/// Validate a vanilla account name: 1..=16 characters, ASCII letters, digits
/// and `_`.
fn validate_player_name(name: &str) -> Result<(), String> {
    let length = name.chars().count();
    if length == 0 {
        return Err("a player name must not be empty".to_owned());
    }
    if length > MAX_PLAYER_NAME_CHARS {
        return Err(format!(
            "a player name is at most {MAX_PLAYER_NAME_CHARS} characters"
        ));
    }
    if !name
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || character == '_')
    {
        return Err(format!(
            "player name {name:?} may only contain ASCII letters, digits and _"
        ));
    }
    Ok(())
}

/// Validate an invitation token: `uuid:<canonical uuid>` or
/// `name:<lowercase account name>`.
fn validate_invite_token(token: &str) -> Result<(), String> {
    if let Some(uuid) = token.strip_prefix(UUID_INVITE) {
        canonical_uuid(uuid)?;
        return Ok(());
    }
    if let Some(name) = token.strip_prefix(NAME_INVITE) {
        validate_player_name(name)?;
        if name != name.to_ascii_lowercase() {
            return Err(format!(
                "name invitation {token:?} must store the account name in lowercase"
            ));
        }
        return Ok(());
    }
    Err(format!(
        "invitation {token:?} must start with uuid: or name:"
    ))
}

fn uuid_invite(uuid: &str) -> String {
    format!("{UUID_INVITE}{uuid}")
}

fn name_invite(name: &str) -> Option<String> {
    validate_player_name(name)
        .ok()
        .map(|()| format!("{NAME_INVITE}{}", name.to_ascii_lowercase()))
}

/// The UUID inside a `uuid:` token.
fn token_uuid(token: &str) -> Option<&str> {
    token.strip_prefix(UUID_INVITE)
}

/// Parse a UUID written as 32 hexadecimal digits, with or without the four
/// canonical hyphens. Uppercase is accepted; the canonical form is lowercase.
fn parse_uuid(text: &str) -> Result<u128, String> {
    let bytes = text.as_bytes();
    let hex = if bytes.len() == 36 {
        for (index, byte) in bytes.iter().enumerate() {
            if matches!(index, 8 | 13 | 18 | 23) {
                if *byte != b'-' {
                    return Err(format!("{text:?} is not a UUID"));
                }
            } else if !byte.is_ascii_hexdigit() {
                return Err(format!("{text:?} is not a UUID"));
            }
        }
        bytes
            .iter()
            .filter(|byte| **byte != b'-')
            .map(|byte| *byte as char)
            .collect::<String>()
    } else if bytes.len() == 32 && bytes.iter().all(u8::is_ascii_hexdigit) {
        text.to_owned()
    } else {
        return Err(format!("{text:?} is not a UUID"));
    };
    u128::from_str_radix(&hex, 16).map_err(|_| format!("{text:?} is not a UUID"))
}

/// Format a UUID as lowercase `8-4-4-4-12`.
fn format_uuid(value: u128) -> String {
    let hex = format!("{value:032x}");
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

/// Parse a UUID and require its canonical lowercase hyphenated form.
fn canonical_uuid(text: &str) -> Result<String, String> {
    let canonical = format_uuid(parse_uuid(text)?);
    if canonical != text {
        return Err(format!("UUID {text:?} is not canonical"));
    }
    Ok(canonical)
}

/// Read a compound entry without allocating a UTF-16 key per lookup.
fn field<'a>(nbt: &'a Compound, key: &str) -> Option<&'a Tag> {
    nbt.iter()
        .find(|(name, _)| name.0.iter().copied().eq(key.encode_utf16()))
        .map(|(_, value)| value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    use mod_api::prelude::PlayersHost;
    use mod_api::testing::FakeHost;
    use mod_api::{
        AttachmentAccess, AttachmentHost, Attachments, CommandArgument, DimensionKey,
        PermissionLevel,
    };

    fn u(value: u128) -> String {
        format_uuid(value)
    }

    fn set_test_now(now: i64) {
        TEST_NOW.with(|clock| clock.set(now));
    }

    fn team(owner: u128, name: &str, now: i64) -> TeamsState {
        let mut state = TeamsState::default();
        state
            .create(name, &u(owner), now)
            .expect("valid fixture team");
        state
    }

    fn invite_and_join(state: &mut TeamsState, team_name: &str, owner: u128, member: u128) {
        let member_uuid = u(member);
        state
            .invite(team_name, &u(owner), &uuid_invite(&member_uuid))
            .expect("owner invites fixture member");
        state
            .join(team_name, &member_uuid, &format!("Player{member}"))
            .expect("invited fixture member joins");
    }

    fn invocation(literals: &[&str], arguments: Vec<CommandArgument>) -> CommandInvocation {
        CommandInvocation::new(
            literals.iter().map(|word| (*word).to_owned()).collect(),
            arguments,
            DimensionKey::OVERWORLD,
            [0.0, 64.0, 0.0],
        )
    }

    fn word_arg(name: &str, value: &str) -> CommandArgument {
        CommandArgument::new(
            name.to_owned(),
            CommandArgumentValue::String(value.to_owned()),
        )
    }

    fn player_source(player: PlayerRef) -> CommandSource {
        CommandSource::Player {
            player,
            permission: PermissionLevel::All,
        }
    }

    fn run(host: &mut FakeHost, source: &CommandSource, command: &CommandInvocation) -> Flow {
        let mut event = RunModCommandEvent {
            source,
            command,
            cancelled: false,
        };
        Mod.run_mod_command(host, &mut event)
    }

    fn feedback_from(host: &FakeHost, start: usize) -> String {
        host.commands.feedback[start..]
            .iter()
            .map(|text| format!("{text:?}"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn player_host(uuid: u128, entity: u32, name: &str) -> (FakeHost, PlayerRef) {
        let mut host = FakeHost::new();
        host.join(uuid, entity).name = name.to_owned();
        let player = host.player(uuid).expect("joined player is online");
        (host, player)
    }

    fn saved(host: &mut FakeHost) -> TeamsState {
        TEAMS
            .get_existing(&mut host.attachments, Holder::Level)
            .expect("saved teams decode")
            .expect("teams are present")
    }

    /// A store with one map per holder, as the game keeps them. `FakeHost`
    /// deliberately answers every holder from one map, which cannot show
    /// holder isolation.
    #[derive(Default)]
    struct PerHolderStore {
        maps: HashMap<Holder, Attachments>,
    }

    impl AttachmentHost for PerHolderStore {
        fn attachments(
            &mut self,
            holder: Holder,
            _access: AttachmentAccess,
        ) -> Result<&mut Attachments, AttachmentError> {
            Ok(self.maps.entry(holder).or_default())
        }
    }

    #[test]
    fn default_encodes_the_documented_empty_schema() {
        let state = TeamsState::default();
        assert!(state.is_empty());
        assert_eq!(state.len(), 0);
        assert!(state.player_team().is_empty());

        let nbt = state.encode();
        assert_eq!(field(&nbt, "version"), Some(&Tag::Int(SCHEMA_VERSION)));
        assert_eq!(field(&nbt, "teams"), Some(&Tag::Compound(Compound::new())));
        assert_eq!(
            field(&nbt, "player_team"),
            Some(&Tag::Compound(Compound::new()))
        );
        assert_eq!(TeamsState::decode(&nbt), Ok(state));
    }

    #[test]
    fn create_records_the_owner_and_refuses_duplicates() {
        let alice = u(1);
        let mut state = TeamsState::default();
        state.create("Alpha", &alice, 7).expect("create Alpha");

        let alpha = state.team("Alpha").expect("Alpha exists");
        assert_eq!(alpha.owner_uuid(), &alice);
        assert_eq!(alpha.created_at(), 7);
        assert_eq!(alpha.member_count(), 1);
        assert!(alpha.has_member(&alice));
        assert!(alpha.is_owner(&alice));
        assert_eq!(state.team_name_of(&alice), Some("Alpha"));
        assert_eq!(state.team("alpha").map(Team::name), Some("Alpha"));

        assert!(
            state.create("alpha", &u(2), 8).is_err(),
            "team names are unique ignoring case"
        );
        assert!(
            state.create("Beta", &alice, 8).is_err(),
            "a player may belong to one team only"
        );
        assert_eq!(state.len(), 1);
        assert_eq!(state.player_team().len(), 1);
    }

    #[test]
    fn invite_join_and_leave_consume_the_invitation() {
        let owner = u(1);
        let bob = u(2);
        let mut state = team(1, "Alpha", 10);

        assert!(
            state
                .invite("Alpha", &owner, &uuid_invite(&bob))
                .expect("invite Bob")
        );
        assert!(
            !state
                .invite("Alpha", &owner, &uuid_invite(&bob))
                .expect("re-invite is a no-op"),
            "the same invitation is not added twice"
        );
        assert_eq!(state.team("Alpha").expect("team").invites().len(), 1);
        assert_eq!(
            state.team("Alpha").expect("team").invites().first(),
            Some(&uuid_invite(&bob))
        );

        state
            .join("Alpha", &bob, "Bob")
            .expect("Bob joins with the UUID invitation");
        assert_eq!(state.team_name_of(&bob), Some("Alpha"));
        assert!(state.team("Alpha").expect("team").invites().is_empty());

        assert_eq!(state.leave(&bob), Ok("Alpha".to_owned()));
        assert_eq!(state.team_name_of(&bob), None);
        assert!(!state.team("Alpha").expect("team").has_member(&bob));
        assert!(state.leave(&bob).is_err(), "leaving twice is refused");

        // A name invitation covers an offline player: the UUID is unknown but
        // the lowercase account name is enough when they join.
        let carol = u(3);
        assert!(
            state
                .invite("Alpha", &owner, "name:carol")
                .expect("offline name invitation")
        );
        state
            .join("Alpha", &carol, "Carol")
            .expect("Carol joins with the name invitation");
        assert_eq!(state.team_name_of(&carol), Some("Alpha"));
        assert!(
            state.team("Alpha").expect("team").invites().is_empty(),
            "the name invitation is consumed too"
        );
    }

    #[test]
    fn join_requires_an_invitation_and_respects_the_member_limit() {
        let owner = u(0);
        let mut state = team(0, "Alpha", 1);

        assert!(
            state.join("Alpha", &u(1), "Player1").is_err(),
            "no invitation, no join"
        );

        for member in 1..MAX_MEMBERS as u128 {
            let uuid = u(member);
            state
                .invite("Alpha", &owner, &uuid_invite(&uuid))
                .expect("owner invites");
            state
                .join("Alpha", &uuid, &format!("Player{member}"))
                .expect("member joins");
        }
        assert_eq!(
            state.team("Alpha").expect("team").member_count(),
            MAX_MEMBERS
        );

        let overflow = u(MAX_MEMBERS as u128);
        state
            .invite("Alpha", &owner, &uuid_invite(&overflow))
            .expect("invite the 65th player");
        let error = state
            .join("Alpha", &overflow, "Overflow")
            .expect_err("the team is full");
        assert!(error.contains("full"));
        assert!(
            state
                .team("Alpha")
                .expect("team")
                .invites()
                .contains(&uuid_invite(&overflow)),
            "a refused join must not consume the invitation"
        );
        assert_eq!(state.team_name_of(&overflow), None);
    }

    #[test]
    fn kick_and_disband_are_owner_only() {
        let owner = u(1);
        let outsider = u(3);
        let mut state = team(1, "Alpha", 1);
        invite_and_join(&mut state, "Alpha", 1, 2);

        assert!(
            state.kick("Alpha", &u(2), &u(1)).is_err(),
            "a member may not kick the owner"
        );
        assert!(
            state.kick("Alpha", &owner, &u(1)).is_err(),
            "the owner may not kick themselves"
        );
        assert!(
            state.kick("Alpha", &owner, &u(3)).is_err(),
            "an outsider is not a member"
        );
        state
            .kick("Alpha", &owner, &u(2))
            .expect("the owner kicks the member");
        assert_eq!(state.team_name_of(&u(2)), None);
        assert!(!state.team("Alpha").expect("team").has_member(&u(2)));

        assert!(
            state.disband("Alpha", &u(2)).is_err(),
            "only the owner may disband"
        );
        assert_eq!(state.disband("Alpha", &owner), Ok(1));
        assert!(state.team("Alpha").is_none());
        assert!(state.player_team().is_empty());
        assert_eq!(state.team_name_of(&owner), None);

        // The name is free again after a disband.
        state.create("Alpha", &outsider, 9).expect("reuse the name");
        assert_eq!(state.team_name_of(&outsider), Some("Alpha"));
    }

    #[test]
    fn the_team_limit_is_enforced() {
        let mut state = TeamsState::default();
        for index in 0..MAX_TEAMS {
            state
                .create(&format!("Team{index}"), &u(index as u128), 1)
                .expect("team below the limit");
        }
        assert_eq!(state.len(), MAX_TEAMS);
        let error = state
            .create("OneTooMany", &u(MAX_TEAMS as u128), 1)
            .expect_err("the 257th team is refused");
        assert!(error.contains("256"));
        assert_eq!(state.len(), MAX_TEAMS);
    }

    #[test]
    fn nbt_round_trip_keeps_every_field_and_order() {
        let mut state = team(3, "Zulu", 12);
        invite_and_join(&mut state, "Zulu", 3, 1);
        state
            .invite("Zulu", &u(3), "name:carol")
            .expect("offline invitation");
        state.create("Alpha", &u(2), 34).expect("second team");

        let nbt = state.encode();
        assert_eq!(field(&nbt, "version"), Some(&Tag::Int(SCHEMA_VERSION)));
        assert_eq!(TeamsState::decode(&nbt), Ok(state.clone()));
        assert_eq!(state.encode(), nbt, "encoding is deterministic");

        let Some(Tag::Compound(teams)) = field(&nbt, "teams") else {
            panic!("teams must encode as a compound");
        };
        let names = teams
            .keys()
            .map(|key| key.to_string().expect("ASCII key"))
            .collect::<Vec<_>>();
        assert_eq!(names, vec!["Alpha".to_owned(), "Zulu".to_owned()]);

        let Some(Tag::Compound(zulu)) = field(teams, "Zulu") else {
            panic!("Zulu record");
        };
        let Some(Tag::List(members)) = field(zulu, "members") else {
            panic!("Zulu members");
        };
        let members = members
            .iter()
            .map(|member| match member {
                Tag::String(value) => value.to_string().expect("ASCII UUID"),
                _ => panic!("member must be a string"),
            })
            .collect::<Vec<_>>();
        assert_eq!(members, vec![u(1), u(3)]);
        let Some(Tag::Long(created_at)) = field(zulu, "created_at") else {
            panic!("created_at");
        };
        assert_eq!(*created_at, 12);
    }

    #[test]
    fn decode_refuses_invalid_payloads() {
        let mut valid_state = team(1, "Alpha", 5);
        valid_state
            .invite("Alpha", &u(1), "name:bob")
            .expect("fixture invitation");
        let valid = valid_state.encode();

        let mut future = valid.clone();
        future.insert("version".into(), Tag::Int(SCHEMA_VERSION + 1));
        assert!(TeamsState::decode(&future).is_err());

        let mut wrong_version = valid.clone();
        wrong_version.insert("version".into(), Tag::String("1".into()));
        assert!(TeamsState::decode(&wrong_version).is_err());

        assert!(TeamsState::decode(&Compound::new()).is_err());

        let mut missing_player_team = valid.clone();
        missing_player_team
            .retain(|key, _| !matches!(key.to_string(), Ok(name) if name == "player_team"));
        assert!(TeamsState::decode(&missing_player_team).is_err());

        let mut wrong_teams = valid.clone();
        wrong_teams.insert("teams".into(), Tag::List(Vec::new()));
        assert!(TeamsState::decode(&wrong_teams).is_err());

        let mut wrong_names = valid.clone();
        let mut record = Compound::new();
        record.insert("name".into(), Tag::String("Beta".into()));
        record.insert("owner_uuid".into(), Tag::String(u(1).as_str().into()));
        record.insert(
            "members".into(),
            Tag::List(vec![Tag::String(u(1).as_str().into())]),
        );
        record.insert("invites".into(), Tag::List(Vec::new()));
        record.insert("created_at".into(), Tag::Long(1));
        let mut teams = Compound::new();
        teams.insert("Alpha".into(), Tag::Compound(record));
        wrong_names.insert("teams".into(), Tag::Compound(teams));
        assert!(TeamsState::decode(&wrong_names).is_err());

        // Two teams whose names differ only by case are refused.
        let mut duplicate_case = valid.clone();
        let mut teams = match field(&valid, "teams") {
            Some(Tag::Compound(teams)) => teams.clone(),
            _ => panic!("fixture teams"),
        };
        let Some(Tag::Compound(alpha)) = field(&teams, "Alpha").cloned() else {
            panic!("fixture Alpha record");
        };
        let mut lower = alpha;
        lower.insert("name".into(), Tag::String("alpha".into()));
        teams.insert("alpha".into(), Tag::Compound(lower));
        duplicate_case.insert("teams".into(), Tag::Compound(teams));
        assert!(TeamsState::decode(&duplicate_case).is_err());

        let mut owner_not_member = valid.clone();
        let mut record = Compound::new();
        record.insert("name".into(), Tag::String("Alpha".into()));
        record.insert("owner_uuid".into(), Tag::String(u(1).as_str().into()));
        record.insert(
            "members".into(),
            Tag::List(vec![Tag::String(u(2).as_str().into())]),
        );
        record.insert("invites".into(), Tag::List(Vec::new()));
        record.insert("created_at".into(), Tag::Long(1));
        let mut teams = Compound::new();
        teams.insert("Alpha".into(), Tag::Compound(record));
        owner_not_member.insert("teams".into(), Tag::Compound(teams));
        owner_not_member.insert("player_team".into(), Tag::Compound(Compound::new()));
        assert!(TeamsState::decode(&owner_not_member).is_err());

        let mut bad_uuid = valid.clone();
        let mut record = Compound::new();
        record.insert("name".into(), Tag::String("Alpha".into()));
        record.insert(
            "members".into(),
            Tag::List(vec![Tag::String("not-a-uuid".into())]),
        );
        record.insert("invites".into(), Tag::List(Vec::new()));
        record.insert("created_at".into(), Tag::Long(1));
        let mut teams = Compound::new();
        teams.insert("Alpha".into(), Tag::Compound(record));
        bad_uuid.insert("teams".into(), Tag::Compound(teams));
        assert!(TeamsState::decode(&bad_uuid).is_err());

        let mut bad_invite = valid.clone();
        let mut teams = match field(&valid, "teams") {
            Some(Tag::Compound(teams)) => teams.clone(),
            _ => panic!("fixture teams"),
        };
        let Some(Tag::Compound(record)) = field(&teams, "Alpha").cloned() else {
            panic!("fixture Alpha record");
        };
        let mut record = record;
        record.insert("invites".into(), Tag::List(vec![Tag::String("Bob".into())]));
        teams.insert("Alpha".into(), Tag::Compound(record));
        bad_invite.insert("teams".into(), Tag::Compound(teams));
        assert!(TeamsState::decode(&bad_invite).is_err());

        // A member with no reverse entry is corrupt.
        let mut missing_reverse = valid.clone();
        missing_reverse.insert("player_team".into(), Tag::Compound(Compound::new()));
        assert!(TeamsState::decode(&missing_reverse).is_err());

        // A reverse entry pointing at a team that does not list the player.
        let mut extra_reverse = valid.clone();
        let mut player_team = Compound::new();
        player_team.insert(
            "00000000-0000-0000-0000-000000000063".into(),
            Tag::String("Alpha".into()),
        );
        extra_reverse.insert("player_team".into(), Tag::Compound(player_team));
        assert!(TeamsState::decode(&extra_reverse).is_err());

        // Too many members.
        let mut too_many_members = valid.clone();
        let mut teams = match field(&valid, "teams") {
            Some(Tag::Compound(teams)) => teams.clone(),
            _ => panic!("fixture teams"),
        };
        let Some(Tag::Compound(record)) = field(&teams, "Alpha").cloned() else {
            panic!("fixture Alpha record");
        };
        let mut record = record;
        let mut members = Vec::new();
        for index in 0..=MAX_MEMBERS as u128 {
            members.push(Tag::String(u(index + 1).as_str().into()));
        }
        record.insert("members".into(), Tag::List(members));
        teams.insert("Alpha".into(), Tag::Compound(record));
        too_many_members.insert("teams".into(), Tag::Compound(teams));
        assert!(TeamsState::decode(&too_many_members).is_err());

        // A negative creation time is refused.
        let mut negative_time = valid.clone();
        let mut teams = match field(&valid, "teams") {
            Some(Tag::Compound(teams)) => teams.clone(),
            _ => panic!("fixture teams"),
        };
        let Some(Tag::Compound(record)) = field(&teams, "Alpha").cloned() else {
            panic!("fixture Alpha record");
        };
        let mut record = record;
        record.insert("created_at".into(), Tag::Long(-1));
        teams.insert("Alpha".into(), Tag::Compound(record));
        negative_time.insert("teams".into(), Tag::Compound(teams));
        assert!(TeamsState::decode(&negative_time).is_err());
    }

    #[test]
    fn player_team_index_is_isolated_and_holder_scoped() {
        let mut state = team(1, "Alpha", 1);
        invite_and_join(&mut state, "Alpha", 1, 3);
        state.create("Beta", &u(2), 2).expect("second team");
        invite_and_join(&mut state, "Beta", 2, 4);

        assert_eq!(state.team_name_of(&u(1)), Some("Alpha"));
        assert_eq!(state.team_name_of(&u(2)), Some("Beta"));
        assert_eq!(state.team_name_of(&u(3)), Some("Alpha"));
        assert_eq!(state.team_name_of(&u(4)), Some("Beta"));
        assert_eq!(state.player_team().len(), 4);
        assert_eq!(state.team("Alpha").expect("Alpha").member_count(), 2);
        assert_eq!(state.team("Beta").expect("Beta").member_count(), 2);
        assert!(!state.team("Alpha").expect("Alpha").has_member(&u(2)));

        let mut store = PerHolderStore::default();
        TEAMS
            .set(&mut store, Holder::Level, state.clone())
            .expect("save on the level");
        assert_eq!(
            TEAMS
                .get_existing(&mut store, Holder::Level)
                .expect("read the level"),
            Some(state)
        );
        assert!(
            TEAMS
                .get_existing(&mut store, Holder::Player(1))
                .expect("read a player holder")
                .is_none(),
            "a level attachment must not leak into a player holder"
        );
    }

    #[test]
    fn invalid_names_and_tokens_are_refused() {
        let mut state = TeamsState::default();
        for bad in [
            "",
            "with space",
            "slash/name",
            "semi;colon",
            "é",
            "tab\tname",
        ] {
            assert!(
                state.create(bad, &u(1), 1).is_err(),
                "team name {bad:?} must be refused"
            );
        }
        let thirty_three = "a".repeat(MAX_TEAM_NAME_CHARS + 1);
        assert!(state.create(&thirty_three, &u(1), 1).is_err());
        assert!(state.is_empty());

        for bad in ["", "bad-name", "with space", "é", "name.too.long"] {
            assert!(
                validate_player_name(bad).is_err(),
                "player name {bad:?} must be refused"
            );
        }
        let seventeen = "a".repeat(MAX_PLAYER_NAME_CHARS + 1);
        assert!(validate_player_name(&seventeen).is_err());

        for bad in ["bob", "uuid:not-a-uuid", "name:Bob", "name:bad-name"] {
            assert!(
                validate_invite_token(bad).is_err(),
                "invitation {bad:?} must be refused"
            );
        }
        assert!(validate_invite_token("name:bob").is_ok());
        assert!(validate_invite_token(&uuid_invite(&u(1))).is_ok());
    }

    #[test]
    fn order_is_deterministic_for_teams_members_and_tokens() {
        let mut state = team(9, "Zulu", 1);
        invite_and_join(&mut state, "Zulu", 9, 3);
        invite_and_join(&mut state, "Zulu", 9, 2);
        state.create("Alpha", &u(8), 2).expect("Alpha");
        state.create("Mike", &u(7), 3).expect("Mike");

        assert_eq!(
            state.teams().keys().collect::<Vec<_>>(),
            vec!["Alpha", "Mike", "Zulu"]
        );
        assert_eq!(
            state
                .team("Zulu")
                .expect("Zulu")
                .members()
                .iter()
                .cloned()
                .collect::<Vec<_>>(),
            vec![u(2), u(3), u(9)]
        );

        let first = state.encode();
        let second = state.encode();
        assert_eq!(first, second);
        assert_eq!(TeamsState::decode(&first), Ok(state.clone()));
        assert_eq!(TeamsState::decode(&second), Ok(state));
    }

    #[test]
    fn command_cycle_create_invite_join_leave_kick_disband() {
        let (mut host, alice) = player_host(1, 100, "Alice");
        host.join(2, 101).name = "Bob".to_owned();
        let bob = host.player(2).expect("Bob is online");
        set_test_now(50);
        let alice_source = player_source(alice);
        let bob_source = player_source(bob);

        let start = host.commands.feedback.len();
        assert_eq!(
            run(
                &mut host,
                &alice_source,
                &invocation(&["team", "create"], vec![word_arg("name", "Alpha")])
            ),
            Flow::Cancel
        );
        assert!(feedback_from(&host, start).contains("created Alpha"));
        assert_eq!(
            saved(&mut host).team("Alpha").expect("Alpha").created_at(),
            50
        );

        let start = host.commands.feedback.len();
        assert_eq!(
            run(
                &mut host,
                &bob_source,
                &invocation(&["team", "join"], vec![word_arg("name", "Alpha")])
            ),
            Flow::Cancel
        );
        assert!(feedback_from(&host, start).contains("need an invitation"));

        let start = host.commands.feedback.len();
        assert_eq!(
            run(
                &mut host,
                &alice_source,
                &invocation(&["team", "invite"], vec![word_arg("player", "Bob")])
            ),
            Flow::Cancel
        );
        assert!(feedback_from(&host, start).contains("invited Bob"));
        assert!(
            saved(&mut host)
                .team("Alpha")
                .expect("Alpha")
                .invites()
                .contains(&uuid_invite(&u(2))),
            "an online invite binds the UUID, not the name"
        );

        let start = host.commands.feedback.len();
        assert_eq!(
            run(
                &mut host,
                &bob_source,
                &invocation(&["team", "join"], vec![word_arg("name", "alpha")])
            ),
            Flow::Cancel
        );
        assert!(feedback_from(&host, start).contains("joined Alpha"));
        assert_eq!(saved(&mut host).team_name_of(&u(2)), Some("Alpha"));

        let start = host.commands.feedback.len();
        assert_eq!(
            run(
                &mut host,
                &bob_source,
                &invocation(&["team", "create"], vec![word_arg("name", "Beta")])
            ),
            Flow::Cancel
        );
        assert!(feedback_from(&host, start).contains("already in team Alpha"));

        let start = host.commands.feedback.len();
        assert_eq!(
            run(
                &mut host,
                &bob_source,
                &invocation(&["team", "leave"], vec![])
            ),
            Flow::Cancel
        );
        assert!(feedback_from(&host, start).contains("left Alpha"));
        assert_eq!(saved(&mut host).team_name_of(&u(2)), None);

        // Re-invite, re-join, then the owner kicks Bob.
        run(
            &mut host,
            &alice_source,
            &invocation(&["team", "invite"], vec![word_arg("player", "Bob")]),
        );
        run(
            &mut host,
            &bob_source,
            &invocation(&["team", "join"], vec![word_arg("name", "Alpha")]),
        );
        let start = host.commands.feedback.len();
        assert_eq!(
            run(
                &mut host,
                &alice_source,
                &invocation(&["team", "kick"], vec![word_arg("player", "Bob")])
            ),
            Flow::Cancel
        );
        assert!(feedback_from(&host, start).contains("kicked"));
        assert_eq!(saved(&mut host).team_name_of(&u(2)), None);

        let start = host.commands.feedback.len();
        assert_eq!(
            run(
                &mut host,
                &alice_source,
                &invocation(&["team", "info"], vec![])
            ),
            Flow::Cancel
        );
        let info = feedback_from(&host, start);
        assert!(info.contains("team: Alpha"));
        assert!(info.contains("owner: Alice"));

        let start = host.commands.feedback.len();
        assert_eq!(
            run(
                &mut host,
                &alice_source,
                &invocation(&["team", "disband"], vec![])
            ),
            Flow::Cancel
        );
        assert!(feedback_from(&host, start).contains("disbanded Alpha"));
        assert!(saved(&mut host).is_empty());
    }

    #[test]
    fn commands_refuse_the_wrong_actor_and_console() {
        let (mut host, alice) = player_host(1, 100, "Alice");
        host.join(2, 101).name = "Bob".to_owned();
        host.join(3, 102).name = "Carol".to_owned();
        let bob = host.player(2).expect("Bob");
        let carol = host.player(3).expect("Carol");
        let alice_source = player_source(alice);
        let bob_source = player_source(bob);
        let carol_source = player_source(carol);
        let console = CommandSource::Console {
            permission: PermissionLevel::Gamemasters,
        };
        set_test_now(10);

        let start = host.commands.feedback.len();
        assert_eq!(
            run(
                &mut host,
                &console,
                &invocation(&["team", "create"], vec![word_arg("name", "Alpha")])
            ),
            Flow::Cancel
        );
        assert!(feedback_from(&host, start).contains("run this as a player"));
        assert!(
            TEAMS
                .get_existing(&mut host.attachments, Holder::Level)
                .expect("read")
                .is_none(),
            "a refused console command must not write state"
        );

        run(
            &mut host,
            &alice_source,
            &invocation(&["team", "create"], vec![word_arg("name", "Alpha")]),
        );
        run(
            &mut host,
            &alice_source,
            &invocation(&["team", "invite"], vec![word_arg("player", "Bob")]),
        );
        run(
            &mut host,
            &bob_source,
            &invocation(&["team", "join"], vec![word_arg("name", "Alpha")]),
        );

        for command in [
            invocation(&["team", "invite"], vec![word_arg("player", "Carol")]),
            invocation(&["team", "kick"], vec![word_arg("player", "Alice")]),
            invocation(&["team", "disband"], vec![]),
        ] {
            let start = host.commands.feedback.len();
            assert_eq!(run(&mut host, &bob_source, &command), Flow::Cancel);
            assert!(feedback_from(&host, start).contains("only the owner"));
        }

        let start = host.commands.feedback.len();
        assert_eq!(
            run(
                &mut host,
                &carol_source,
                &invocation(&["team", "join"], vec![word_arg("name", "Missing")])
            ),
            Flow::Cancel
        );
        assert!(feedback_from(&host, start).contains("unknown team"));

        let start = host.commands.feedback.len();
        assert_eq!(
            run(
                &mut host,
                &carol_source,
                &invocation(&["team", "info"], vec![word_arg("name", "Missing")])
            ),
            Flow::Cancel
        );
        assert!(feedback_from(&host, start).contains("unknown team"));

        let start = host.commands.feedback.len();
        assert_eq!(
            run(
                &mut host,
                &alice_source,
                &invocation(&["team", "kick"], vec![word_arg("player", "Nobody")])
            ),
            Flow::Cancel
        );
        assert!(feedback_from(&host, start).contains("no online player named Nobody"));

        let start = host.commands.feedback.len();
        assert_eq!(
            run(
                &mut host,
                &alice_source,
                &invocation(&["team", "invite"], vec![word_arg("player", "bad-name")])
            ),
            Flow::Cancel
        );
        assert!(feedback_from(&host, start).contains("may only contain"));

        // The operator command needs no player and releases every member.
        let start = host.commands.feedback.len();
        assert_eq!(
            run(
                &mut host,
                &console,
                &invocation(
                    &["team", "admin", "disband"],
                    vec![word_arg("name", "Alpha")]
                )
            ),
            Flow::Cancel
        );
        assert!(feedback_from(&host, start).contains("by operator order"));
        assert!(saved(&mut host).is_empty());
        assert_eq!(saved(&mut host).team_name_of(&u(2)), None);
    }

    #[test]
    fn an_offline_member_can_be_kicked_by_uuid() {
        let (mut host, alice) = player_host(1, 100, "Alice");
        let alice_source = player_source(alice);
        set_test_now(3);

        let mut state = team(1, "Alpha", 3);
        invite_and_join(&mut state, "Alpha", 1, 2);
        TEAMS
            .set(&mut host.attachments, Holder::Level, state)
            .expect("seed the saved state");

        let start = host.commands.feedback.len();
        assert_eq!(
            run(
                &mut host,
                &alice_source,
                &invocation(&["team", "kick"], vec![word_arg("player", &u(2))])
            ),
            Flow::Cancel
        );
        assert!(feedback_from(&host, start).contains(&format!("kicked {}", u(2))));
        assert_eq!(saved(&mut host).team_name_of(&u(2)), None);
        assert_eq!(
            saved(&mut host)
                .team("Alpha")
                .expect("Alpha")
                .member_count(),
            1
        );
    }

    #[test]
    fn command_tree_uses_level_zero_and_the_level_two_operator_override() {
        let mut host = FakeHost::new();
        let mut commands = Vec::new();
        let mut event = RegisterCommandsEvent {
            commands: &mut commands,
        };
        Mod.register_commands(&mut host, &mut event);

        for usage in [
            "team create <name:word>",
            "team invite <player:word>",
            "team join <name:word>",
            "team leave",
            "team info",
            "team info <name:word>",
            "team kick <player:word>",
            "team disband",
        ] {
            let command = commands
                .iter()
                .find(|command| command.usage == usage)
                .unwrap_or_else(|| panic!("missing usage {usage}"));
            assert_eq!(command.level, 0, "{usage} is open to players");
        }
        let admin = commands
            .iter()
            .find(|command| command.usage == "team admin disband <name:word>")
            .expect("admin override is registered");
        assert_eq!(admin.level, 2);
        assert_eq!(commands.len(), 9);
    }

    #[test]
    fn info_shows_only_the_owner_the_invitation_list() {
        let (mut host, alice) = player_host(1, 100, "Alice");
        host.join(2, 101).name = "Bob".to_owned();
        let bob = host.player(2).expect("Bob");
        let alice_source = player_source(alice);
        let bob_source = player_source(bob);

        let mut state = team(1, "Alpha", 5);
        invite_and_join(&mut state, "Alpha", 1, 2);
        state
            .invite("Alpha", &u(1), "name:carol")
            .expect("offline invitation");
        TEAMS
            .set(&mut host.attachments, Holder::Level, state)
            .expect("seed the saved state");

        let start = host.commands.feedback.len();
        run(
            &mut host,
            &alice_source,
            &invocation(&["team", "info"], vec![]),
        );
        let owner_view = feedback_from(&host, start);
        assert!(owner_view.contains("invites: 1"));
        assert!(owner_view.contains("invite: name:carol"));

        let start = host.commands.feedback.len();
        run(
            &mut host,
            &bob_source,
            &invocation(&["team", "info"], vec![]),
        );
        let member_view = feedback_from(&host, start);
        assert!(member_view.contains("invites: 1"));
        assert!(
            !member_view.contains("invite: name:carol"),
            "a plain member does not see the invitation tokens"
        );
        assert!(member_view.contains("owner: Alice"));
    }
}
