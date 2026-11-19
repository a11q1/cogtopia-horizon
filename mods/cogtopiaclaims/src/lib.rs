//! `cogtopiaclaims` P0: a persistent, validated chunk-claim registry, without
//! block protection.
//!
//! This mod owns one attachment key, `cogtopiaclaims:claims`, on
//! [`Holder::Level`]. It stores at most [`MAX_CLAIMS`] claims, each keyed by
//! `dimension:x:z` and described by its owner (UUID and last known name), the
//! optional team snapshot, the level game time of creation and an optional
//! player-chosen label. `/claim here`, `/claim unclaim`, `/claim info`,
//! `/claim list` and `/claim transfer` edit and print that state;
//! `/claim admin unclaim` is the level-2 operator escape hatch.
//!
//! It deliberately does **not** protect anything: breaking or placing a block
//! inside a claim is still allowed by the game. A protection layer needs a
//! block break/place hook that this build does not expose (see `README.md` and
//! `docs/horizon-api-gaps.md`). There is no GUI, no map, no block or item, and
//! no FTB code or asset.
//!
//! NBT schema, version 1:
//!
//! | Field | NBT type | Meaning |
//! | --- | --- | --- |
//! | `version` | `Int` | schema version, currently `1` |
//! | `claims` | `Compound<String -> Compound>` | `dimension:x:z` -> claim record |
//!
//! A claim record is:
//!
//! | Field | NBT type | Meaning |
//! | --- | --- | --- |
//! | `owner_uuid` | `String` | canonical hyphenated UUID of the owner |
//! | `owner_name` | `String` | the owner's account name when the claim was made |
//! | `team_name` | `String` | team snapshot, empty when the claim is personal |
//! | `created_at` | `Long` | level game time of creation |
//! | `name` | `String` | optional label, empty when unnamed |
//!
//! `Compound` is a `BTreeMap` of UTF-16 keys, so the encoding is sorted and
//! deterministic. Claim keys, UUIDs, names and labels are ASCII, where Java's
//! UTF-16 order and byte order agree.
//!
//! Claims belong to no player entity: nothing here is copied on death, synced
//! to a client, or dropped when a player logs out. Logging out does not touch
//! the registry, and this mod implements no `player_logged_out` hook.
use std::collections::BTreeMap;
use std::fmt;

use mod_api::{
    AttachmentCodec, AttachmentError, AttachmentType, Command, CommandArgumentValue,
    CommandInvocation, CommandSource, Compound, Flow, Holder, Hooks, Host, Identifier,
    PermissionLevel, PlayerRef, RegisterCommandsEvent, RunModCommandEvent, ServerHost, Tag, Text,
};

/// The attachment name, under the manifest-owned `cogtopiaclaims` namespace.
const ATTACHMENT_NAME: &str = "claims";
/// NBT schema version written by this build.
const SCHEMA_VERSION: i32 = 1;
/// P0 bound for the number of claims held by one level.
const MAX_CLAIMS: usize = 1024;
/// P0 bound for a claim key, in bytes (every accepted key is ASCII).
const MAX_KEY_CHARS: usize = 128;
/// Vanilla's world border: 30,000,000 blocks from the origin, in chunks.
const MAX_CHUNK_COORD: i32 = 1_875_000;
/// P0 bound for a claim label, in Unicode scalar values.
const MAX_CLAIM_NAME_CHARS: usize = 32;
/// P0 bound for a team snapshot, matching `cogtopiateams`.
const MAX_TEAM_NAME_CHARS: usize = 32;
/// Vanilla's account-name bound.
const MAX_PLAYER_NAME_CHARS: usize = 16;
/// The usage line shown for an unknown `/claim` subcommand.
const USAGE: &str = "usage: /claim here [<name>] | /claim unclaim | /claim info [<x> <z>] | /claim list | /claim transfer <player> | /claim admin unclaim <x> <z>";

/// A chunk of one dimension, the identity of a claim.
///
/// The stored form is `dimension:x:z`, with the dimension as a canonical
/// `namespace:path` identifier and both coordinates as canonical decimal
/// integers. Dimensions themselves contain a colon (`minecraft:overworld`), so
/// parsing splits the two coordinates from the right.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ChunkKey {
    dimension: String,
    x: i32,
    z: i32,
}

impl ChunkKey {
    /// A claim key for chunk `(x, z)` of `dimension`.
    ///
    /// Refuses a dimension that is not a canonical lowercase
    /// `namespace:path` identifier and a coordinate outside vanilla's world
    /// border.
    pub fn new(dimension: &str, x: i32, z: i32) -> Result<Self, String> {
        let dimension = canonical_dimension(dimension)?;
        if !(-MAX_CHUNK_COORD..=MAX_CHUNK_COORD).contains(&x) {
            return Err(format!(
                "chunk x {x} is outside the world border (-{MAX_CHUNK_COORD}..={MAX_CHUNK_COORD})"
            ));
        }
        if !(-MAX_CHUNK_COORD..=MAX_CHUNK_COORD).contains(&z) {
            return Err(format!(
                "chunk z {z} is outside the world border (-{MAX_CHUNK_COORD}..={MAX_CHUNK_COORD})"
            ));
        }
        Ok(Self { dimension, x, z })
    }

    /// The claim key of the chunk containing block `pos`.
    pub fn from_block(dimension: &str, pos: [i32; 3]) -> Result<Self, String> {
        // An arithmetic shift floors negative coordinates; `/ 16` truncates.
        Self::new(dimension, pos[0] >> 4, pos[2] >> 4)
    }

    /// Parse the stored `dimension:x:z` form.
    ///
    /// Every accepted text is canonical: [`Self::to_string`] returns it
    /// unchanged. Padded coordinates (`01`, `-0`, `+1`), uppercase dimensions,
    /// missing parts and out-of-range chunks are refused.
    pub fn parse(text: &str) -> Result<Self, String> {
        if text.len() > MAX_KEY_CHARS {
            return Err(format!(
                "claim key {text:?} is longer than {MAX_KEY_CHARS} bytes"
            ));
        }
        let mut parts = text.rsplitn(3, ':');
        let z_text = parts
            .next()
            .ok_or_else(|| format!("claim key {text:?} must be dimension:x:z"))?;
        let x_text = parts
            .next()
            .ok_or_else(|| format!("claim key {text:?} must be dimension:x:z"))?;
        let dimension = parts
            .next()
            .filter(|dimension| !dimension.is_empty())
            .ok_or_else(|| format!("claim key {text:?} must be dimension:x:z"))?;
        let x = parse_coordinate(x_text, 'x', text)?;
        let z = parse_coordinate(z_text, 'z', text)?;
        Self::new(dimension, x, z)
    }

    /// The canonical dimension id.
    pub fn dimension(&self) -> &str {
        &self.dimension
    }

    /// The chunk x coordinate.
    pub fn x(&self) -> i32 {
        self.x
    }

    /// The chunk z coordinate.
    pub fn z(&self) -> i32 {
        self.z
    }
}

impl fmt::Display for ChunkKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}:{}", self.dimension, self.x, self.z)
    }
}

/// One claim: who owns a chunk and what they called it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Claim {
    owner_uuid: String,
    owner_name: String,
    team_name: String,
    created_at: i64,
    name: String,
}

impl Claim {
    /// The canonical UUID of the owner.
    pub fn owner_uuid(&self) -> &str {
        &self.owner_uuid
    }

    /// The owner's account name when the claim was made.
    pub fn owner_name(&self) -> &str {
        &self.owner_name
    }

    /// The team snapshot, empty when the claim is personal.
    pub fn team_name(&self) -> &str {
        &self.team_name
    }

    /// The level game time of creation.
    pub fn created_at(&self) -> i64 {
        self.created_at
    }

    /// The optional label, empty when unnamed.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Whether `uuid` owns this claim.
    pub fn is_owned_by(&self, uuid: &str) -> bool {
        self.owner_uuid == uuid
    }

    /// Whether this claim carries a non-empty team and `team` names it,
    /// ignoring ASCII case.
    pub fn has_team(&self, team: &str) -> bool {
        !self.team_name.is_empty() && self.team_name.eq_ignore_ascii_case(team)
    }

    /// Whether `uuid`, acting for `team`, may unclaim this chunk.
    ///
    /// P0 only stores a team snapshot: no command fills it yet, because the
    /// teams attachment has no shared read API. The rule is already here so a
    /// teams bridge only has to pass the caller's team name.
    pub fn can_manage(&self, uuid: &str, team: Option<&str>) -> bool {
        self.is_owned_by(uuid) || team.is_some_and(|team| self.has_team(team))
    }
}

/// The whole saved claim state of a level.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClaimsState {
    claims: BTreeMap<String, Claim>,
}

impl ClaimsState {
    /// The empty state, used as the attachment default.
    pub fn empty() -> Self {
        Self::default()
    }

    /// The claims in deterministic key order.
    pub fn claims(&self) -> &BTreeMap<String, Claim> {
        &self.claims
    }

    /// The number of claims.
    pub fn len(&self) -> usize {
        self.claims.len()
    }

    /// Whether no chunk is claimed.
    pub fn is_empty(&self) -> bool {
        self.claims.is_empty()
    }

    /// The claim of `key`, if any.
    pub fn claim(&self, key: &ChunkKey) -> Option<&Claim> {
        self.claims.get(&key.to_string())
    }

    /// The claim stored under the exact `dimension:x:z` text, if any.
    pub fn claim_by_text(&self, key: &str) -> Option<&Claim> {
        self.claims.get(key)
    }

    /// Claim `key` for `owner_uuid`, with `team_name` (possibly empty) and an
    /// optional label.
    ///
    /// Refuses a duplicate chunk (a chunk has exactly one owner), an invalid
    /// owner UUID, name, team or label, a negative `now`, and a state already
    /// holding [`MAX_CLAIMS`]. Nothing is written when the call fails.
    pub fn claim_chunk(
        &mut self,
        key: &ChunkKey,
        owner_uuid: &str,
        owner_name: &str,
        team_name: &str,
        name: &str,
        now: i64,
    ) -> Result<Claim, String> {
        let owner_uuid = canonical_uuid(owner_uuid)?;
        validate_player_name(owner_name)?;
        validate_team_name(team_name)?;
        validate_claim_name(name)?;
        if now < 0 {
            return Err("the creation time must not be negative".to_owned());
        }
        let key_text = key.to_string();
        if let Some(existing) = self.claims.get(&key_text) {
            return Err(format!(
                "{key_text} is already claimed by {} ({})",
                existing.owner_name, existing.owner_uuid
            ));
        }
        if self.claims.len() >= MAX_CLAIMS {
            return Err(format!(
                "this level already holds {MAX_CLAIMS} claims; unclaim a chunk first"
            ));
        }
        let claim = Claim {
            owner_uuid,
            owner_name: owner_name.to_owned(),
            team_name: team_name.to_owned(),
            created_at: now,
            name: name.to_owned(),
        };
        self.claims.insert(key_text, claim.clone());
        Ok(claim)
    }

    /// Remove the claim of `key` for its owner or for a member of its team.
    ///
    /// Refuses an unclaimed chunk, an invalid actor UUID and an actor who
    /// neither owns the claim nor names its team.
    pub fn unclaim(
        &mut self,
        key: &ChunkKey,
        actor_uuid: &str,
        actor_team: Option<&str>,
    ) -> Result<Claim, String> {
        let actor_uuid = canonical_uuid(actor_uuid)?;
        let key_text = key.to_string();
        let Some(claim) = self.claims.get(&key_text) else {
            return Err(format!("{key_text} is not claimed"));
        };
        if !claim.can_manage(&actor_uuid, actor_team) {
            return Err(format!(
                "{key_text} belongs to {} ({}), not to you",
                claim.owner_name, claim.owner_uuid
            ));
        }
        self.claims
            .remove(&key_text)
            .ok_or_else(|| format!("{key_text} is not claimed"))
    }

    /// Operator-only removal: no ownership check.
    pub fn force_unclaim(&mut self, key: &ChunkKey) -> Result<Claim, String> {
        let key_text = key.to_string();
        self.claims
            .remove(&key_text)
            .ok_or_else(|| format!("{key_text} is not claimed"))
    }

    /// Move the claim of `key` from `actor_uuid` to `target_uuid`.
    ///
    /// Only the owner may transfer, and only to another player. The owner name
    /// stored with the claim becomes `target_name`.
    pub fn transfer(
        &mut self,
        key: &ChunkKey,
        actor_uuid: &str,
        target_uuid: &str,
        target_name: &str,
    ) -> Result<(), String> {
        let actor_uuid = canonical_uuid(actor_uuid)?;
        let target_uuid = canonical_uuid(target_uuid)?;
        validate_player_name(target_name)?;
        if actor_uuid == target_uuid {
            return Err("a claim cannot be transferred to its owner".to_owned());
        }
        let key_text = key.to_string();
        let Some(claim) = self.claims.get_mut(&key_text) else {
            return Err(format!("{key_text} is not claimed"));
        };
        if !claim.is_owned_by(&actor_uuid) {
            return Err(format!(
                "{key_text} belongs to {} ({}), not to you",
                claim.owner_name, claim.owner_uuid
            ));
        }
        claim.owner_uuid = target_uuid;
        claim.owner_name = target_name.to_owned();
        Ok(())
    }

    /// The claims owned by `uuid` or carrying `team`, in key order.
    ///
    /// A claim matching both is listed once.
    pub fn claims_of(&self, uuid: &str, team: Option<&str>) -> Vec<(&str, &Claim)> {
        self.claims
            .iter()
            .filter(|(_, claim)| {
                claim.is_owned_by(uuid) || team.is_some_and(|team| claim.has_team(team))
            })
            .map(|(key, claim)| (key.as_str(), claim))
            .collect()
    }

    /// Encode the payload in the documented schema. Every value this build
    /// constructs is already valid; [`Self::decode`] is the validating side.
    pub fn encode(&self) -> Compound {
        let mut nbt = Compound::new();
        nbt.insert("version".into(), Tag::Int(SCHEMA_VERSION));

        let mut claims = Compound::new();
        for (key, claim) in &self.claims {
            let mut record = Compound::new();
            record.insert(
                "owner_uuid".into(),
                Tag::String(claim.owner_uuid.as_str().into()),
            );
            record.insert(
                "owner_name".into(),
                Tag::String(claim.owner_name.as_str().into()),
            );
            record.insert(
                "team_name".into(),
                Tag::String(claim.team_name.as_str().into()),
            );
            record.insert("created_at".into(), Tag::Long(claim.created_at));
            record.insert("name".into(), Tag::String(claim.name.as_str().into()));
            claims.insert(key.as_str().into(), Tag::Compound(record));
        }
        nbt.insert("claims".into(), Tag::Compound(claims));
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

        let entries = match field(nbt, "claims") {
            Some(Tag::Compound(entries)) => entries,
            Some(_) => return Err("claims must be a compound".to_owned()),
            None => return Err("missing claims".to_owned()),
        };
        if entries.len() > MAX_CLAIMS {
            return Err(format!(
                "claims holds {} entries; the P0 limit is {MAX_CLAIMS}",
                entries.len()
            ));
        }

        let mut claims = BTreeMap::new();
        for (key, value) in entries {
            let key_text = key
                .to_string()
                .map_err(|_| "claims contains a key that is not valid UTF-16".to_owned())?;
            if ChunkKey::parse(&key_text)?.to_string() != key_text {
                return Err(format!("claim key {key_text:?} is not canonical"));
            }
            let Tag::Compound(record) = value else {
                return Err(format!("the claim of {key_text} must be a compound"));
            };
            let claim = decode_claim(&key_text, record)?;
            claims.insert(key_text, claim);
        }

        Ok(Self { claims })
    }
}

fn decode_claim(key_text: &str, record: &Compound) -> Result<Claim, String> {
    let owner_uuid = string_field(record, "owner_uuid")?;
    let owner_uuid = canonical_uuid(&owner_uuid)?;

    let owner_name = string_field(record, "owner_name")?;
    validate_player_name(&owner_name)?;

    let team_name = string_field(record, "team_name")?;
    validate_team_name(&team_name).map_err(|error| format!("claim {key_text}: {error}"))?;

    let created_at = match field(record, "created_at") {
        Some(Tag::Long(value)) => *value,
        Some(_) => return Err(format!("claim {key_text} has a non-long created_at")),
        None => return Err(format!("claim {key_text} has no created_at")),
    };
    if created_at < 0 {
        return Err(format!("claim {key_text} has a negative created_at"));
    }

    let name = string_field(record, "name")?;
    validate_claim_name(&name).map_err(|error| format!("claim {key_text}: {error}"))?;

    Ok(Claim {
        owner_uuid,
        owner_name,
        team_name,
        created_at,
        name,
    })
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
static CLAIMS: AttachmentType<ClaimsState> = AttachmentType {
    namespace: "cogtopiaclaims",
    name: ATTACHMENT_NAME,
    default: ClaimsState::empty,
    codec: Some(AttachmentCodec {
        encode: encode_attachment,
        decode: decode_attachment,
    }),
    copy_on_death: false,
    sync: false,
};

fn encode_attachment(state: &ClaimsState) -> Result<Compound, AttachmentError> {
    Ok(state.encode())
}

fn decode_attachment(nbt: &Compound) -> Result<ClaimsState, AttachmentError> {
    ClaimsState::decode(nbt).map_err(|_| AttachmentError::Decode)
}

#[derive(Default)]
struct Mod;

#[mod_api::horizon_mod]
impl Hooks for Mod {
    /// Every `/claim` usage is open to players (level 0); ownership is
    /// enforced by the state, not by operator level. The one exception is
    /// `/claim admin unclaim`, the level-2 operator override.
    fn register_commands(&self, _host: &mut dyn ServerHost, event: &mut RegisterCommandsEvent<'_>) {
        event.commands.push(Command::new("claim here"));
        event.commands.push(Command::new("claim here <name:word>"));
        event.commands.push(Command::new("claim unclaim"));
        event.commands.push(Command::new("claim info"));
        event
            .commands
            .push(Command::new("claim info <x:integer> <z:integer>"));
        event.commands.push(Command::new("claim list"));
        event
            .commands
            .push(Command::new("claim transfer <player:player>"));
        event.commands.push(Command::op(
            "claim admin unclaim <x:integer> <z:integer>",
            2,
        ));
    }

    /// Execute an already parsed `/claim` usage. The server has checked the
    /// usage's permission level and parsed the arguments before this runs.
    fn run_mod_command(
        &self,
        host: &mut dyn ServerHost,
        event: &mut RunModCommandEvent<'_>,
    ) -> Flow {
        if event.command.literals.first().map(String::as_str) != Some("claim") {
            return Flow::Continue;
        }
        let outcome = match event.command.literals.get(1).map(String::as_str) {
            Some("here") => here_command(host, event),
            Some("unclaim") => unclaim_command(host, event),
            Some("info") => info_command(host, event),
            Some("list") => list_command(host, event),
            Some("transfer") => transfer_command(host, event),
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
                    .feedback(Text::literal(format!("claim: {error}")));
            }
        }
        Flow::Cancel
    }
}

/// `/claim here [<name>]`: claim the chunk at the command's position.
fn here_command(
    host: &mut dyn ServerHost,
    event: &RunModCommandEvent<'_>,
) -> Result<Vec<String>, String> {
    let player = player_source(event)?;
    let actor_uuid = format_uuid(player.uuid());
    let actor_name = account_name(host, player)?;
    let context = command_context(host, event)?;
    let label = optional_word(event.command, "name")?.unwrap_or_default();

    let mut state = load(host)?;
    let claim = state.claim_chunk(
        &context.key,
        &actor_uuid,
        &actor_name,
        "",
        &label,
        now(host, player),
    )?;
    save(host, &state)?;

    let owned = state.claims_of(&actor_uuid, None).len();
    let named = if claim.name().is_empty() {
        String::new()
    } else {
        format!(" ({})", claim.name())
    };
    Ok(vec![format!(
        "claim: claimed {}{named}; you hold {owned} claim(s) of {MAX_CLAIMS} on this level",
        context.key
    )])
}

/// `/claim unclaim`: release the chunk at the command's position.
fn unclaim_command(
    host: &mut dyn ServerHost,
    event: &RunModCommandEvent<'_>,
) -> Result<Vec<String>, String> {
    let player = player_source(event)?;
    let actor_uuid = format_uuid(player.uuid());
    let context = command_context(host, event)?;

    let mut state = load(host)?;
    let claim = state.unclaim(&context.key, &actor_uuid, None)?;
    save(host, &state)?;
    Ok(vec![format!(
        "claim: released {} from {} ({})",
        context.key, claim.owner_name, claim.owner_uuid
    )])
}

/// `/claim info [<x> <z>]`: describe the chunk at the command's position, or
/// the named chunk of the caller's dimension.
fn info_command(
    host: &mut dyn ServerHost,
    event: &RunModCommandEvent<'_>,
) -> Result<Vec<String>, String> {
    let x = optional_integer(event.command, "x")?;
    let z = optional_integer(event.command, "z")?;
    let context = command_context(host, event)?;
    let key = match (x, z) {
        (Some(x), Some(z)) => ChunkKey::new(&context.dimension, x, z)?,
        (None, None) => context.key,
        _ => return Err("give both <x> and <z>, or neither".to_owned()),
    };
    let state = load(host)?;
    Ok(format_claim(&key.to_string(), state.claim(&key)))
}

/// `/claim list`: the claims the caller owns, in key order.
fn list_command(
    host: &mut dyn ServerHost,
    event: &RunModCommandEvent<'_>,
) -> Result<Vec<String>, String> {
    let player = player_source(event)?;
    let actor_uuid = format_uuid(player.uuid());
    let state = load(host)?;
    let owned = state.claims_of(&actor_uuid, None);
    let mut lines = vec![format!(
        "claim: {} claim(s) of {MAX_CLAIMS} on this level belong to you ({} total)",
        owned.len(),
        state.len()
    )];
    for (key, claim) in owned {
        if claim.name().is_empty() {
            lines.push(format!("  {key}"));
        } else {
            lines.push(format!("  {key} — {}", claim.name()));
        }
    }
    Ok(lines)
}

/// `/claim transfer <player>`: hand the chunk at the command's position to an
/// online player. Owner only.
fn transfer_command(
    host: &mut dyn ServerHost,
    event: &RunModCommandEvent<'_>,
) -> Result<Vec<String>, String> {
    let player = player_source(event)?;
    let actor_uuid = format_uuid(player.uuid());
    let target = match event.command.argument("player") {
        Some(CommandArgumentValue::Player(target)) => *target,
        Some(_) => return Err("player must be an online player".to_owned()),
        None => return Err("missing argument <player>".to_owned()),
    };
    let target_uuid = format_uuid(target.uuid());
    let target_name = account_name(host, target)?;
    let context = command_context(host, event)?;

    let mut state = load(host)?;
    state.transfer(&context.key, &actor_uuid, &target_uuid, &target_name)?;
    save(host, &state)?;
    Ok(vec![format!(
        "claim: transferred {} to {target_name} ({target_uuid})",
        context.key
    )])
}

/// `/claim admin unclaim <x> <z>`: operator-only removal in the execution
/// dimension.
fn admin_command(
    host: &mut dyn ServerHost,
    event: &RunModCommandEvent<'_>,
) -> Result<Vec<String>, String> {
    if event.command.literals.get(2).map(String::as_str) != Some("unclaim") {
        return Err(USAGE.to_owned());
    }
    if event.source.permission() < PermissionLevel::Gamemasters {
        return Err("this usage needs permission level 2".to_owned());
    }
    let x = integer_argument(event.command, "x")?;
    let z = integer_argument(event.command, "z")?;
    let dimension = command_dimension(host, event)?;
    let key = ChunkKey::new(&dimension, x, z)?;
    let mut state = load(host)?;
    let claim = state.force_unclaim(&key)?;
    save(host, &state)?;
    Ok(vec![format!(
        "claim: removed the claim of {} ({}) on {key} by operator order",
        claim.owner_name, claim.owner_uuid
    )])
}

/// The dimension and chunk a context command runs against.
struct Context {
    dimension: String,
    key: ChunkKey,
}

/// The command's dimension and the chunk containing its execution position.
///
/// A player's position is their own feet unless `/execute positioned` moved
/// the execution; the dimension is the player's own level. A console or
/// command-block source uses the execution dimension.
fn command_context(host: &dyn Host, event: &RunModCommandEvent<'_>) -> Result<Context, String> {
    let dimension = command_dimension(host, event)?;
    let x = floor_i32(event.command.position[0])
        .ok_or_else(|| "cannot read the command's x position".to_owned())?;
    let z = floor_i32(event.command.position[2])
        .ok_or_else(|| "cannot read the command's z position".to_owned())?;
    let key = ChunkKey::new(&dimension, x >> 4, z >> 4)?;
    Ok(Context { dimension, key })
}

/// The dimension the command's claims belong to.
#[cfg(not(test))]
fn command_dimension(host: &dyn Host, event: &RunModCommandEvent<'_>) -> Result<String, String> {
    match event.source {
        CommandSource::Player { player, .. } => player
            .dimension(host)
            .map(|id| id.to_string())
            .ok_or_else(|| "cannot read your dimension".to_owned()),
        _ => event
            .command
            .dimension
            .id(host)
            .ok_or_else(|| "cannot read the command dimension".to_owned()),
    }
}

#[cfg(test)]
thread_local! {
    /// `FakeHost` answers no `dimension_key_id` read during the Packages
    /// phase, which is the phase unit tests run in. The player branch is the
    /// production code path; only the console branch is faked here.
    static TEST_DIMENSION: std::cell::RefCell<Option<String>> =
        const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
fn command_dimension(host: &dyn Host, event: &RunModCommandEvent<'_>) -> Result<String, String> {
    if let CommandSource::Player { player, .. } = event.source {
        return player
            .dimension(host)
            .map(|id| id.to_string())
            .ok_or_else(|| "cannot read your dimension".to_owned());
    }
    Ok(TEST_DIMENSION.with(|dimension| {
        dimension
            .borrow()
            .clone()
            .unwrap_or_else(|| "minecraft:overworld".to_owned())
    }))
}

/// The lines of `/claim info`, in deterministic order.
fn format_claim(key: &str, claim: Option<&Claim>) -> Vec<String> {
    let Some(claim) = claim else {
        return vec![format!("claim: {key} is unclaimed")];
    };
    let mut first = format!(
        "claim: {key} is owned by {} ({})",
        claim.owner_name, claim.owner_uuid
    );
    if !claim.team_name.is_empty() {
        first.push_str(&format!(", team {}", claim.team_name));
    }
    first.push_str(&format!(", created at {}", claim.created_at));
    let mut lines = vec![first];
    if !claim.name.is_empty() {
        lines.push(format!("  name: {}", claim.name));
    }
    lines
}

/// The executing player, or a refusal for the console, a command block or a
/// function without a player source.
fn player_source(event: &RunModCommandEvent<'_>) -> Result<PlayerRef, String> {
    match event.source {
        CommandSource::Player { player, .. } => Ok(*player),
        _ => Err("run this as a player; claims belong to players".to_owned()),
    }
}

/// A player's account name, or a refusal when the server cannot read it.
fn account_name(host: &dyn Host, player: PlayerRef) -> Result<String, String> {
    let name = player
        .name(host)
        .ok_or_else(|| "cannot read your account name".to_owned())?;
    validate_player_name(&name)?;
    Ok(name)
}

/// Read an optional `<name:word>`.
fn optional_word(inv: &CommandInvocation, name: &str) -> Result<Option<String>, String> {
    match inv.argument(name) {
        Some(CommandArgumentValue::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(format!("{name} must be a word")),
        None => Ok(None),
    }
}

/// Read `<name:integer>` as text.
fn integer_argument(inv: &CommandInvocation, name: &str) -> Result<i32, String> {
    match inv.argument(name) {
        Some(CommandArgumentValue::Integer(value)) => Ok(*value),
        Some(_) => Err(format!("{name} must be an integer")),
        None => Err(format!("missing argument <{name}>")),
    }
}

/// Read an optional `<name:integer>`.
fn optional_integer(inv: &CommandInvocation, name: &str) -> Result<Option<i32>, String> {
    match inv.argument(name) {
        Some(CommandArgumentValue::Integer(value)) => Ok(Some(*value)),
        Some(_) => Err(format!("{name} must be an integer")),
        None => Ok(None),
    }
}

/// The state of the level the command runs in.
///
/// The SDK exposes no server-global attachment holder: [`Holder::Level`] is
/// the level in place for the hook. A claim key still carries its dimension,
/// so the payload is self-describing; on a multi-dimension server each
/// dimension's level keeps its own bounded map (see `README.md`). A saved
/// payload that does not decode is an error, never a silent default.
fn load(host: &mut dyn ServerHost) -> Result<ClaimsState, String> {
    CLAIMS
        .get_existing(host.attachments(), Holder::Level)
        .map(|state| state.unwrap_or_default())
        .map_err(|error| format!("cannot read the saved claims: {error:?}"))
}

/// Persist the state through the attachment codec.
fn save(host: &mut dyn ServerHost, state: &ClaimsState) -> Result<(), String> {
    CLAIMS
        .set(host.attachments(), Holder::Level, state.clone())
        .map_err(|error| format!("cannot save the claims: {error:?}"))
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

/// Floor a command position to a block coordinate.
fn floor_i32(value: f64) -> Option<i32> {
    if !value.is_finite() {
        return None;
    }
    let floored = value.floor();
    if floored < f64::from(i32::MIN) || floored > f64::from(i32::MAX) {
        return None;
    }
    Some(floored as i32)
}

/// Validate a claim key coordinate: canonical decimal, in the world border.
fn parse_coordinate(text: &str, axis: char, key: &str) -> Result<i32, String> {
    if text.starts_with('+') {
        return Err(format!(
            "claim key {key:?} must not write a {axis} coordinate with a plus sign"
        ));
    }
    let digits = text.strip_prefix('-').unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(format!(
            "claim key {key:?} has an invalid {axis} coordinate {text:?}"
        ));
    }
    if digits.len() > 1 && digits.starts_with('0') {
        return Err(format!(
            "claim key {key:?} must not pad its {axis} coordinate with zeros"
        ));
    }
    if text == "-0" {
        return Err(format!(
            "claim key {key:?} must write a zero {axis} coordinate as 0"
        ));
    }
    let value: i32 = text
        .parse()
        .map_err(|_| format!("claim key {key:?} has an out-of-range {axis} coordinate {text:?}"))?;
    if !(-MAX_CHUNK_COORD..=MAX_CHUNK_COORD).contains(&value) {
        return Err(format!(
            "claim key {key:?} has a {axis} coordinate outside the world border (-{MAX_CHUNK_COORD}..={MAX_CHUNK_COORD})"
        ));
    }
    Ok(value)
}

/// A dimension id must be a canonical lowercase `namespace:path` identifier.
fn canonical_dimension(dimension: &str) -> Result<String, String> {
    let Some(id) = Identifier::parse_namespaced(dimension) else {
        return Err(format!(
            "dimension {dimension:?} must be a lowercase namespace:path identifier"
        ));
    };
    let canonical = id.to_string();
    if canonical != dimension {
        return Err(format!(
            "dimension {dimension:?} is not canonical; write {canonical}"
        ));
    }
    Ok(canonical)
}

/// Validate a claim label: empty, or 1..=32 characters among ASCII letters,
/// digits and `_ - . +`.
fn validate_claim_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Ok(());
    }
    let length = name.chars().count();
    if length > MAX_CLAIM_NAME_CHARS {
        return Err(format!(
            "a claim label is at most {MAX_CLAIM_NAME_CHARS} characters"
        ));
    }
    if !name.chars().all(|character| {
        character.is_ascii_alphanumeric() || matches!(character, '_' | '-' | '.' | '+')
    }) {
        return Err(format!(
            "claim label {name:?} may only contain ASCII letters, digits and _ - . +"
        ));
    }
    Ok(())
}

/// Validate a team snapshot: empty, or 1..=32 characters among ASCII letters,
/// digits and `_ - . +` (the `cogtopiateams` rule).
fn validate_team_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Ok(());
    }
    let length = name.chars().count();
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
mod tests;
