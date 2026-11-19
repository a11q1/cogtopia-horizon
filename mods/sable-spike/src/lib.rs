//! sable-spike: the smallest real Horizon mod for the Sable workstream.
//!
//! It proves two things on the pinned SDK:
//! 1. a server command that reads a player's position and level id;
//! 2. a data-declared content block shipped in the same native package.
//!
//! It deliberately claims no physics. Sable's body model needs APIs the SDK
//! does not expose yet (see the workstream report).
use mod_api::{
    self, Command, CommandSource, Flow, Hooks, RegisterCommandsEvent, RunModCommandEvent,
    ServerHost, Text,
};

#[derive(Default)]
struct Mod;

#[mod_api::horizon_mod]
impl Hooks for Mod {
    /// The command tree of every server world (and each `/reload`).
    fn register_commands(&self, _host: &mut dyn ServerHost, event: &mut RegisterCommandsEvent<'_>) {
        event.commands.push(Command::new("sable-spike"));
    }

    /// `/sable-spike`: report the caller's position and dimension id.
    fn run_mod_command(
        &self,
        host: &mut dyn ServerHost,
        event: &mut RunModCommandEvent<'_>,
    ) -> Flow {
        if !event.command.literals.iter().any(|word| word == "sable-spike") {
            return Flow::Continue;
        }
        let line = match event.source {
            CommandSource::Player { player, .. } => {
                let entity = player.entity();
                let pos = entity.position(host);
                let level = entity.level(host);
                let dimension = level.and_then(|level| level.dimension().id(host));
                match (pos, dimension) {
                    (Some([x, y, z]), Some(dimension)) => format!(
                        "sable-spike: pos {x:.3} {y:.3} {z:.3} in {dimension}"
                    ),
                    (Some([x, y, z]), None) => {
                        format!("sable-spike: pos {x:.3} {y:.3} {z:.3} in an unnamed dimension")
                    }
                    (None, dimension) => format!(
                        "sable-spike: position unavailable (dimension {:?})",
                        dimension
                    ),
                }
            }
            _ => "sable-spike: run this as a player".to_owned(),
        };
        let _ = host.commands().feedback(Text::literal(line));
        Flow::Cancel
    }
}
